//! The Android surface: what the Kotlin foreground service calls to start and stop the receiver.
//!
//! The service owns a cast, not the window, so the receiver lives on a thread of its own with a Tokio
//! runtime on it. Start is idempotent - the service may be started twice by the system - and stop wakes the
//! run loop through the same `Notify` the tray uses on a desktop.

use std::sync::{Arc, Mutex};

use clap::Parser;

use jni::EnvUnowned;
use jni::objects::{JClass, JObject, JString};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jint};
use tokio::sync::Notify;

struct Running {
    shutdown: Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Start the receiver on `port`, with `name` as the device a Cast picker shows and `device_id` as the
/// stable id senders recognise it by.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_yukarikaname_openchromecast_ReceiverService_nativeStart(
    mut env: EnvUnowned,
    _class: JClass,
    port: jint,
    name: JString,
    device_id: JString,
    player: JObject,
    log_path: JString,
    verbose: jboolean,
) -> jboolean {
    env.with_env(|env| -> jni::errors::Result<jboolean> {
        let name: String = name
            .mutf8_chars(env)
            .map(|value| value.to_string())
            .unwrap_or_default();
        let device_id: String = device_id.mutf8_chars(env)?.to_string();
        let log_path: String = log_path.mutf8_chars(env)?.to_string();

        let Ok(mut running) = RUNNING.lock() else {
            return Ok(JNI_FALSE);
        };
        if running.is_some() {
            return Ok(JNI_TRUE);
        }

        let args = [
            "openchromecast".to_string(),
            "--port".to_string(),
            port.to_string(),
            "--player".to_string(),
            "none".to_string(),
            "--friendly-name".to_string(),
            name,
            "--device-id".to_string(),
            device_id,
        ];
        let Ok(mut cli) = crate::config::Cli::try_parse_from(&args) else {
            return Ok(JNI_FALSE);
        };
        cli.verbose = u8::from(verbose);
        crate::init_android_tracing(&cli, std::path::Path::new(&log_path));

        // The player is Kotlin's, because Android has no mpv to spawn: the receiver talks to it through the
        // bridge, and its listener writes the status back through `nativeStatus`.
        let Ok(vm) = env.get_java_vm() else {
            return Ok(JNI_FALSE);
        };
        let Ok(player) = env.new_global_ref(&player) else {
            return Ok(JNI_FALSE);
        };
        crate::player::android::install(vm, player);

        let shutdown = Arc::new(Notify::new());
        let signal = shutdown.clone();
        let thread = std::thread::spawn(move || match tokio::runtime::Runtime::new() {
            Ok(runtime) => {
                let _ = runtime.block_on(crate::run_receiver(cli, signal));
            }
            Err(error) => {
                eprintln!("openchromecast: no runtime for the receiver: {error}");
            }
        });

        *running = Some(Running {
            shutdown,
            thread: Some(thread),
        });
        Ok(JNI_TRUE)
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Stop the receiver and wait for its thread, which returns as soon as the run loop sees the signal.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_yukarikaname_openchromecast_ReceiverService_nativeStop(
    _env: EnvUnowned,
    _class: JClass,
) -> jboolean {
    let running = match RUNNING.lock() {
        Ok(mut running) => running.take(),
        Err(_) => None,
    };
    match running {
        Some(running) => {
            running.shutdown.notify_waiters();
            if let Some(thread) = running.thread {
                let _ = thread.join();
            }
            JNI_TRUE
        }
        None => JNI_FALSE,
    }
}

/// The Kotlin player saying what it is doing. Called from the ExoPlayer listener, on a JVM thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_yukarikaname_openchromecast_ReceiverPlayer_nativeStatus(
    mut env: EnvUnowned,
    _class: JClass,
    status: JString,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        if let Ok(text) = status.mutf8_chars(env) {
            crate::player::android::apply_status(&text.to_string());
        }
        Ok(())
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}
