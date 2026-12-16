//! The Android player: ExoPlayer, behind JNI.
//!
//! Android has no mpv to spawn, so the player lives on the Kotlin side and this module is the same command
//! channel with a Java object at the end of it. Status travels back the other way: the ExoPlayer listener
//! writes a JSON snapshot into `nativeStatus`, and that is what a sender reads as the cast's state.
//!
//! Every call attaches the calling thread, which is what the JVM asks for and what tokio's workers are not.

use std::sync::{Arc, OnceLock};

use jni::JavaVM;
use jni::objects::{Global, JObject, JValue};
use jni::signature::RuntimeMethodSignature;
use jni::strings::JNIString;
use serde::Deserialize;
use tokio::sync::{Mutex, mpsc};

use super::{PlayerCommand, PlayerHandle, PlayerSnapshot, PlayerState};

struct Bridge {
    vm: JavaVM,
    player: Global<JObject<'static>>,
    snapshot: Arc<Mutex<PlayerSnapshot>>,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

impl Bridge {
    fn with_env<F>(&self, f: F)
    where
        F: FnOnce(&mut jni::Env),
    {
        let _ = self.vm.attach_current_thread(|env| {
            f(env);
            Ok::<(), jni::errors::Error>(())
        });
    }

    fn call(&self, method: &str, signature: &str, args: &[JValue]) {
        self.with_env(|env| {
            let name = JNIString::new(method);
            let signature =
                RuntimeMethodSignature::from_str(signature).expect("valid player method signature");
            let _ = env.call_method(
                self.player.as_obj(),
                &name,
                signature.method_signature(),
                args,
            );
        });
    }

    fn call_string(&self, method: &str, value: &str) {
        self.with_env(|env| {
            let Ok(string) = env.new_string(value) else {
                return;
            };
            let name = JNIString::new(method);
            let signature = RuntimeMethodSignature::from_str("(Ljava/lang/String;)V")
                .expect("valid player method signature");
            let _ = env.call_method(
                self.player.as_obj(),
                &name,
                signature.method_signature(),
                &[JValue::Object(&string)],
            );
        });
    }

    fn call_float(&self, method: &str, value: f32) {
        self.call(method, "(F)V", &[JValue::Float(value)]);
    }

    fn call_bool(&self, method: &str, value: bool) {
        self.call(method, "(Z)V", &[JValue::Bool(value)]);
    }

    fn call_void(&self, method: &str) {
        self.call(method, "()V", &[]);
    }
}

/// Remember the player the service handed over, and the snapshot its status writes to.
pub fn install(vm: JavaVM, player: Global<JObject<'static>>) -> Arc<Mutex<PlayerSnapshot>> {
    let snapshot = Arc::new(Mutex::new(PlayerSnapshot::default()));
    // A second service start hands over a second object; the first one is the one the receiver already has
    // a channel to, so keep it.
    let _ = BRIDGE.set(Bridge {
        vm,
        player,
        snapshot: snapshot.clone(),
    });
    BRIDGE.get().expect("just set").snapshot.clone()
}

/// The command channel, if a player was installed. `None` before the service has handed one over.
pub fn spawn() -> Option<PlayerHandle> {
    let snapshot = BRIDGE.get()?.snapshot.clone();
    let (tx, mut rx) = mpsc::channel(32);
    let snap = snapshot.clone();
    tokio::spawn(async move {
        while let Some(command) = rx.recv().await {
            let Some(bridge) = BRIDGE.get() else {
                break;
            };
            match command {
                PlayerCommand::Load {
                    url,
                    position,
                    autoplay,
                    video,
                    title,
                    cover,
                } => {
                    let spec = serde_json::json!({
                        "url": url,
                        "position": position,
                        "autoplay": autoplay,
                        "video": video,
                        "title": title,
                        "cover": cover,
                    });
                    bridge.call_string("load", &spec.to_string());
                    let mut state = snap.lock().await;
                    state.state = PlayerState::Buffering;
                    state.position = position;
                    state.end_error = false;
                }
                PlayerCommand::Play => bridge.call_void("play"),
                PlayerCommand::Pause => bridge.call_void("pause"),
                PlayerCommand::Seek(position) => bridge.call_float("seek", position),
                PlayerCommand::Stop => bridge.call_void("stop"),
                PlayerCommand::SetVolume(level) => {
                    bridge.call_float("setVolume", level);
                    snap.lock().await.volume = level;
                }
                PlayerCommand::SetMute(muted) => {
                    bridge.call_bool("setMute", muted);
                    snap.lock().await.muted = muted;
                }
                PlayerCommand::GetSnapshot(reply) => {
                    let _ = reply.send(snap.lock().await.clone());
                }
            }
        }
    });
    Some(PlayerHandle::new(tx, snapshot))
}

/// What the ExoPlayer listener reports. Every field is optional: a report is a status, not a full state.
#[derive(Deserialize)]
struct Status {
    state: Option<String>,
    position: Option<f32>,
    duration: Option<f32>,
    volume: Option<f32>,
    muted: Option<bool>,
    error: Option<bool>,
}

/// The upcall: the Kotlin player saying what it is doing.
pub fn apply_status(text: &str) {
    let Ok(status) = serde_json::from_str::<Status>(text) else {
        return;
    };
    let Some(bridge) = BRIDGE.get() else {
        return;
    };
    // A JVM thread, not a tokio worker, so a blocking lock is the right one.
    let mut snapshot = bridge.snapshot.blocking_lock();
    if let Some(state) = status.state {
        snapshot.state = match state.as_str() {
            "PLAYING" => PlayerState::Playing,
            "PAUSED" => PlayerState::Paused,
            "BUFFERING" => PlayerState::Buffering,
            "ENDED" => PlayerState::Ended,
            _ => PlayerState::Idle,
        };
    }
    if let Some(position) = status.position {
        snapshot.position = position;
    }
    if let Some(duration) = status.duration {
        snapshot.duration = duration;
    }
    if let Some(volume) = status.volume {
        snapshot.volume = volume;
    }
    if let Some(muted) = status.muted {
        snapshot.muted = muted;
    }
    if let Some(error) = status.error {
        snapshot.end_error = error;
    }
}
