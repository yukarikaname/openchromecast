//! Media namespace: `urn:x-cast:com.google.cast.media`.
//!
//! Handles `LOAD`, `PLAY`, `PAUSE`, `SEEK`, `STOP`, `GET_STATUS` and publishes
//! live `MEDIA_STATUS` updates while a session is active.

use crate::player::{PlayerSnapshot, PlayerState};
use crate::server::{MessageSink, NS_MEDIA, Shared, payload_json, send_json};
use crate::state::MediaInfo;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::time::Duration;
use tracing::{info, warn};

/// Commands this receiver advertises. PAUSE|SEEK|STREAM_VOLUME|STREAM_MUTE
/// (15) plus QUEUE_NEXT (64) and QUEUE_PREV (128) so the sender enables the
/// next/previous controls. Bit values match the Android Cast SDK /
/// pychromecast constants.
const SUPPORTED_MEDIA_COMMANDS: i64 = 15 | 64 | 128;

pub async fn handle(
    msg: &crate::proto::cast_channel::CastMessage,
    tx: &MessageSink,
    shared: &Shared,
) -> Result<()> {
    let payload = payload_json(msg)?;
    let kind = payload
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let rid = payload.get("requestId").cloned().unwrap_or(json!(0));
    let media_session_id = payload
        .get("mediaSessionId")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    // The Cast SDK keeps the last `sequenceNumber` it saw in a media status and
    // sends it back on its next request, so remember and echo it.
    if let Some(n) = payload.get("sequenceNumber").and_then(|v| v.as_i64())
        && let Some(s) = shared.state.lock().await.session.as_mut()
    {
        s.sequence_number = Some(n);
    }

    match kind.as_str() {
        "LOAD" => handle_load(msg, tx, shared, &payload, &rid).await,
        "PLAY" => {
            shared.player.play().await?;
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "PAUSE" => {
            shared.player.pause().await?;
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "SEEK" => {
            let t = payload
                .get("currentTime")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32;
            shared.player.seek(t).await?;
            // The Android Cast SDK calls these PLAYBACK_START and PLAYBACK_PAUSE on the wire.
            match payload.get("resumeState").and_then(|v| v.as_str()) {
                Some("PLAYBACK_START") => shared.player.play().await?,
                Some("PLAYBACK_PAUSE") => shared.player.pause().await?,
                _ => {}
            }
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "STOP" => {
            // VLC sends media STOP+LOAD bursts when a track starts/advances.
            // Stopping mpv immediately aborts the just-issued loadfile opening
            // ("Opening failed or was aborted") and kills audio. Debounce:
            // only actually stop if no LOAD arrives shortly after.
            let load_gen = {
                let st = shared.state.lock().await;
                st.media_load_generation
            };
            let shared2 = shared.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(800)).await;
                let gen_now = {
                    let st = shared2.state.lock().await;
                    st.media_load_generation
                };
                if gen_now == load_gen {
                    let _ = shared2.player.stop().await;
                }
            });
            respond_media_status_idle(tx, msg, shared, &rid).await
        }
        "GET_STATUS" => respond_media_status(tx, msg, shared, &rid, media_session_id).await,
        "QUEUE_LOAD" => handle_queue_load(msg, tx, shared, &payload, &rid).await,
        "QUEUE_INSERT" => handle_queue_insert(msg, tx, shared, &payload, &rid).await,
        "QUEUE_NEXT" => {
            let moved = {
                let mut st = shared.state.lock().await;
                match st.session.as_mut() {
                    Some(s) if !s.queue.is_empty() && s.queue_index + 1 < s.queue.len() => {
                        s.queue_index += 1;
                        true
                    }
                    _ => false,
                }
            };
            info!("QUEUE_NEXT received (moved={moved})");
            if moved {
                play_queue_item(shared, true).await?;
            }
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "QUEUE_PREV" => {
            let moved = {
                let mut st = shared.state.lock().await;
                match st.session.as_mut() {
                    Some(s) if !s.queue.is_empty() && s.queue_index > 0 => {
                        s.queue_index -= 1;
                        true
                    }
                    _ => false,
                }
            };
            info!("QUEUE_PREV received (moved={moved})");
            if moved {
                play_queue_item(shared, true).await?;
            }
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "QUEUE_REMOVE" => {
            // `itemIds` names the entries to drop. Removing the one that is
            // playing moves on to whatever follows it.
            let ids: Vec<usize> = payload
                .get("itemIds")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_u64())
                        .map(|v| v as usize)
                        .collect()
                })
                .unwrap_or_default();
            let (changed, playing_removed) = {
                let mut st = shared.state.lock().await;
                match st.session.as_mut() {
                    Some(s) if !s.queue.is_empty() && !ids.is_empty() => {
                        let current = s.queue_index;
                        let mut kept = Vec::new();
                        let mut before = 0usize;
                        for (i, item) in s.queue.drain(..).enumerate() {
                            if ids.contains(&i) {
                                continue;
                            }
                            if i < current {
                                before += 1;
                            }
                            kept.push(item);
                        }
                        s.queue = kept;
                        s.queue_index = if s.queue.is_empty() {
                            0
                        } else {
                            before.min(s.queue.len() - 1)
                        };
                        (true, ids.contains(&current))
                    }
                    _ => (false, false),
                }
            };
            info!(
                "QUEUE_REMOVE ids={ids:?} (changed={changed}, playing_removed={playing_removed})"
            );
            if changed && playing_removed {
                play_queue_item(shared, true).await?;
            }
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "QUEUE_REORDER" => {
            // `itemIds` is the complete new order of the existing entries.
            let order: Vec<usize> = payload
                .get("itemIds")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_u64())
                        .map(|v| v as usize)
                        .collect()
                })
                .unwrap_or_default();
            let changed = {
                let mut st = shared.state.lock().await;
                match st.session.as_mut() {
                    Some(s) if s.queue.len() > 1 && order.len() == s.queue.len() => {
                        let mut seen = std::collections::HashSet::new();
                        let valid = order.iter().all(|i| *i < s.queue.len() && seen.insert(*i));
                        if valid {
                            let playing = s.queue.get(s.queue_index).cloned();
                            let old = std::mem::take(&mut s.queue);
                            s.queue = order.iter().map(|i| old[*i].clone()).collect();
                            if let Some(cur) = playing {
                                s.queue_index = s
                                    .queue
                                    .iter()
                                    .position(|m| m.content_id == cur.content_id)
                                    .unwrap_or(0);
                            }
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            };
            info!("QUEUE_REORDER (applied={changed})");
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        "QUEUE_UPDATE" => {
            // Next/previous are sent as QUEUE_UPDATE with a `jump` offset by
            // the Android Cast SDK / pychromecast (jump=1 next, jump=-1 prev).
            // Repeat/shuffle settings are acknowledged and otherwise ignored.
            let jump = payload.get("jump").and_then(|v| v.as_i64()).unwrap_or(0);
            let wanted = payload
                .get("currentItemId")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let moved = {
                let mut st = shared.state.lock().await;
                match st.session.as_mut() {
                    Some(s) if !s.queue.is_empty() => {
                        let target = match wanted {
                            Some(id) => Some(id),
                            None if jump >= 0 => Some(s.queue_index + jump as usize),
                            None => s.queue_index.checked_sub((-jump) as usize),
                        };
                        match target {
                            Some(t) if t < s.queue.len() => {
                                s.queue_index = t;
                                true
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            };
            info!("QUEUE_UPDATE jump={jump} (moved={moved})");
            if moved {
                play_queue_item(shared, true).await?;
            }
            respond_media_status(tx, msg, shared, &rid, media_session_id).await
        }
        other => {
            warn!("unhandled media message type: {other}");
            Ok(())
        }
    }
}

async fn handle_load(
    msg: &crate::proto::cast_channel::CastMessage,
    tx: &MessageSink,
    shared: &Shared,
    payload: &Value,
    rid: &Value,
) -> Result<()> {
    let media = payload
        .get("media")
        .context("LOAD without a media object")?;
    let content_id = media
        .get("contentId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // A cast plays a stream from the network. `file:` or a bare path is the host's own disk, and a
    // sender on the network does not get to name what this machine reads; `data:` is a payload wearing
    // a URL. Refuse with an idle status the sender understands, not a connection left hanging.
    if !playable(&content_id) {
        warn!("refusing a content id that is not an http(s) url: {content_id:?}");
        return respond_media_status_idle(tx, msg, shared, rid).await;
    }

    let content_type = media
        .get("contentType")
        .and_then(|v| v.as_str())
        .unwrap_or("video/mp4")
        .to_string();
    let stream_type = media
        .get("streamType")
        .and_then(|v| v.as_str())
        .unwrap_or("BUFFERED")
        .to_string();
    let autoplay = payload
        .get("autoplay")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let current_time = payload
        .get("currentTime")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;

    // The picture the sender offers, when this is the load that carries one: a sender retry burst often
    // drops `images` after the first, and the first is the one that has it.
    let cover = match media
        .get("metadata")
        .and_then(|m| m.get("images"))
        .and_then(|i| i.get(0))
        .and_then(|i| i.get("url"))
        .and_then(|u| u.as_str())
    {
        Some(url) => crate::cover::fetch(url)
            .await
            .map(|p| p.to_string_lossy().to_string()),
        None => None,
    };

    // What the sender says the track is called. It is in `metadata.title`, and it is the name a person
    // should see - mpv would name the stream after its URL otherwise, which is how now-playing came to
    // read "stream".
    let title = media
        .get("metadata")
        .and_then(|m| m.get("title"))
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string());

    // The whole request. What a sender puts in `metadata` and `queueData` is what decides whether a track
    // can be named and pictured at all, and no sender documents what it sends.
    if let Ok(text) = serde_json::to_string(payload) {
        tracing::debug!("LOAD payload: {text}");
    }

    // Sender-supplied extras the Cast SDK expects echoed back in the status.
    let credentials = media
        .get("credentials")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let active_track_ids = payload
        .get("activeTrackIds")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_i64()).collect::<Vec<i64>>());

    // Remember the media on the active session (echoed back in MEDIA_STATUS).
    // A re-cast of the SAME track is not a new queue entry (no duplicates).
    let session_id;
    let skip_load;
    {
        let mut st = shared.state.lock().await;
        // Bump the load counter: any LOAD following a media STOP cancels the
        // debounced stop (VLC's STOP+LOAD burst must not halt playback).
        st.media_load_generation = st.media_load_generation.wrapping_add(1);
        // Absorb VLC's STOP+LOAD burst: ignore repeated LOADs of the SAME
        // contentId that arrive within ~1.5s of the last one. The burst sends
        // STOP+LOAD every ~30-60ms and, once the track is playing, each LOAD
        // re-issues `loadfile replace`, killing the stream before audio is
        // heard (mpv log: loadfile -> Opening done -> audio ready -> 26ms
        // later another loadfile -> EOF -> "Stream ends prematurely at 0").
        let now = std::time::Instant::now();
        let burst_dup = st.last_load.as_ref().is_some_and(|(cid, at)| {
            cid == &content_id && now.duration_since(*at) < Duration::from_millis(1500)
        });
        if !burst_dup {
            st.last_load = Some((content_id.clone(), now));
        }
        let Some(s) = st.session.as_mut() else {
            warn!("LOAD received but no session is running; ignoring");
            return Ok(());
        };
        session_id = s.id.clone();
        let already_this = s.media.as_ref().is_some_and(|m| m.content_id == content_id);
        // Also dedupe while the same track is still starting up (loading/
        // buffering) so the tail of the burst does not interrupt the opening.
        let starting = matches!(
            shared.player.snapshot().await.state,
            PlayerState::Loading | PlayerState::Buffering
        );
        if already_this {
            // Re-cast of the current track: keep it the active item without
            // appending a duplicate to the queue.
            if let Some(pos) = s.queue.iter().position(|m| m.content_id == content_id) {
                s.queue_index = pos;
            }
            skip_load = starting || burst_dup;
        } else {
            let item = MediaInfo {
                content_id: content_id.clone(),
                content_type: content_type.clone(),
                stream_type: stream_type.clone(),
                metadata: media.get("metadata").cloned(),
            };
            s.media = Some(item.clone());
            s.credentials = credentials.clone();
            s.active_track_ids = active_track_ids.clone();
            // Build a playlist from consecutive casts: the first LOAD starts
            // the queue, later LOADs append so next/previous controls become
            // enabled and PREVIOUS can navigate back through cast tracks.
            // (A true full playlist still comes from QUEUE_LOAD/QUEUE_INSERT.)
            if s.queue.is_empty() {
                s.queue = vec![item];
                s.queue_index = 0;
            } else {
                s.queue.push(item);
                s.queue_index = s.queue.len() - 1;
            }
            skip_load = burst_dup;
        }
    }

    info!(
        "LOAD contentId={content_id} type={content_type} autoplay={autoplay} t={current_time} skip_load={skip_load}"
    );
    if !skip_load {
        shared
            .player
            .load(
                &content_id,
                current_time,
                autoplay,
                content_type.starts_with("video"),
                title,
                cover,
            )
            .await?;
    }

    respond_media_status(tx, msg, shared, rid, 0).await?;

    // Publish live MEDIA_STATUS updates while this session lives.
    spawn_status_poller(tx.clone(), shared.clone(), session_id);
    Ok(())
}

/// Build the current `MEDIA_STATUS.status` object (if a session is active).
async fn media_status(shared: &Shared) -> Option<Value> {
    let st = shared.state.lock().await;
    let session = st.session.as_ref()?;
    let snap = shared.player.snapshot().await;
    let state_str = player_state_cast(snap.state);
    let media = session.media.as_ref().map(|m| {
        let mut media = m.to_json(Some(snap.duration));
        if let Some(c) = &session.credentials {
            media["credentials"] = json!(c);
        }
        media
    });
    let mut status = json!({
        "mediaSessionId": session.media_session_id,
        "playbackRate": 1,
        "playerState": state_str,
        "currentTime": snap.position,
        "supportedMediaCommands": SUPPORTED_MEDIA_COMMANDS,
        "volume": { "level": st.volume, "muted": st.muted },
        "media": media,
    });
    if !session.queue.is_empty() {
        let items: Vec<Value> = session
            .queue
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let duration = (i == session.queue_index).then_some(snap.duration);
                json!({"itemId": i, "media": m.to_json(duration)})
            })
            .collect();
        status["items"] = json!(items);
        // The Android SDK reads these from the status root, not from queueData.
        status["currentItemId"] = json!(session.queue_index);
        status["repeatMode"] = json!("REPEAT_OFF");
        status["shuffle"] = json!(false);
    }
    if let Some(ids) = &session.active_track_ids {
        status["activeTrackIds"] = json!(ids);
    }
    if snap.state == PlayerState::Ended {
        status["idleReason"] = json!("FINISHED");
    } else if snap.state == PlayerState::Idle && snap.end_error {
        // The stream died because the sender switched profiles. That is an
        // error, not a finished track: reporting FINISHED here is what makes
        // VLC retry LOAD in a loop.
        status["idleReason"] = json!("ERROR");
    }
    Some(status)
}

async fn respond_media_status(
    tx: &MessageSink,
    msg: &crate::proto::cast_channel::CastMessage,
    shared: &Shared,
    rid: &Value,
    _media_session_id: u32,
) -> Result<()> {
    if let Some(status) = media_status(shared).await {
        let mut payload = json!({ "requestId": rid, "status": [status], "type": "MEDIA_STATUS" });
        // Echo the request's `sequenceNumber` alongside `requestId`.
        if let Some(n) = shared
            .state
            .lock()
            .await
            .session
            .as_ref()
            .and_then(|s| s.sequence_number)
        {
            payload["sequenceNumber"] = json!(n);
        }
        send_json(tx, "receiver-0", &msg.source_id, NS_MEDIA, &payload).await?;
    }
    Ok(())
}

/// Respond to media STOP with an IDLE status.
async fn respond_media_status_idle(
    tx: &MessageSink,
    msg: &crate::proto::cast_channel::CastMessage,
    shared: &Shared,
    rid: &Value,
) -> Result<()> {
    let st = shared.state.lock().await;
    let mid = st.session.as_ref().map(|s| s.media_session_id);
    let media = st
        .session
        .as_ref()
        .and_then(|s| s.media.as_ref())
        .map(|m| m.to_json(None));
    let status = json!({
        "mediaSessionId": mid,
        "playerState": "IDLE",
        "idleReason": "CANCELLED",
        "supportedMediaCommands": SUPPORTED_MEDIA_COMMANDS,
        "volume": { "level": st.volume, "muted": st.muted },
        "media": media,
    });
    send_json(
        tx,
        "receiver-0",
        &msg.source_id,
        NS_MEDIA,
        &json!({ "requestId": rid, "status": [status], "type": "MEDIA_STATUS" }),
    )
    .await
}

/// Poll the player and push unsolicited MEDIA_STATUS updates.
fn spawn_status_poller(tx: MessageSink, shared: Shared, session_id: String) {
    tokio::spawn(async move {
        let mut last = PlayerSnapshot::default();
        loop {
            tokio::time::sleep(Duration::from_millis(1000)).await;

            let alive = shared
                .state
                .lock()
                .await
                .session
                .as_ref()
                .map(|s| s.id == session_id)
                .unwrap_or(false);
            if !alive {
                break;
            }

            let snap = shared.player.snapshot().await;
            // Never push IDLE/Ended unsolicited. Senders like VLC read an
            // unsolicited IDLE - with any idleReason, FINISHED included - as
            // "the load failed" while they are still buffering, and switch
            // stream configuration. They ask GET_STATUS for the rest, and a
            // message with no requestId is dropped while they wait for one.
            if matches!(snap.state, PlayerState::Idle | PlayerState::Ended) {
                continue;
            }
            let changed = snap.state != last.state
                || (snap.position - last.position).abs() > 0.5
                || snap.duration != last.duration;
            if !changed {
                continue;
            }

            if let Some(status) = media_status(&shared).await {
                let payload = json!({ "status": [status], "type": "MEDIA_STATUS" });
                if send_json(&tx, "receiver-0", &session_id, NS_MEDIA, &payload)
                    .await
                    .is_err()
                {
                    break;
                }
            }
            last = snap;
        }
    });
}

/// Build a `MediaInfo` from a Cast `media` object (if it has a contentId).
fn media_info_from(media: &Value) -> Option<MediaInfo> {
    let content_id = media.get("contentId")?.as_str()?.to_string();
    // A media item names a stream the receiver can open; anything else is not one.
    if !playable(&content_id) {
        return None;
    }

    let content_type = media
        .get("contentType")
        .and_then(|v| v.as_str())
        .unwrap_or("video/mp4")
        .to_string();
    let stream_type = media
        .get("streamType")
        .and_then(|v| v.as_str())
        .unwrap_or("BUFFERED")
        .to_string();
    Some(MediaInfo {
        content_id,
        content_type,
        stream_type,
        metadata: media.get("metadata").cloned(),
    })
}

/// Play the item at the session's current queue index.
async fn play_queue_item(shared: &Shared, autoplay: bool) -> Result<()> {
    let item = {
        let mut st = shared.state.lock().await;
        let session = match st.session.as_mut() {
            Some(s) => s,
            None => return Ok(()),
        };
        if session.queue.is_empty() {
            return Ok(());
        }
        let idx = session.queue_index.min(session.queue.len() - 1);
        let item = session.queue[idx].clone();
        session.media = Some(item.clone());
        item
    };
    info!(
        "queue: now playing {} ({})",
        item.content_id, item.content_type
    );
    let cover = match item.cover_url().map(str::to_string) {
        Some(url) => crate::cover::fetch(&url)
            .await
            .map(|path| path.to_string_lossy().to_string()),
        None => None,
    };
    shared
        .player
        .load(
            &item.content_id,
            0.0,
            autoplay,
            item.content_type.starts_with("video"),
            item.title(),
            cover,
        )
        .await?;
    Ok(())
}

/// `QUEUE_LOAD { items, startIndex }`: replace the whole queue and play.
async fn handle_queue_load(
    msg: &crate::proto::cast_channel::CastMessage,
    tx: &MessageSink,
    shared: &Shared,
    payload: &Value,
    rid: &Value,
) -> Result<()> {
    let items: Vec<MediaInfo> = payload
        .get("items")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|it| it.get("media").and_then(media_info_from))
                .collect()
        })
        .unwrap_or_default();
    let start = payload
        .get("startIndex")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    {
        let mut st = shared.state.lock().await;
        if let Some(s) = st.session.as_mut() {
            s.queue = items;
            s.queue_index = start.min(s.queue.len().saturating_sub(1));
        }
    }
    play_queue_item(shared, true).await?;
    respond_media_status(tx, msg, shared, rid, 0).await
}

/// `QUEUE_INSERT { items }`: append to the queue; start playing if empty.
async fn handle_queue_insert(
    msg: &crate::proto::cast_channel::CastMessage,
    tx: &MessageSink,
    shared: &Shared,
    payload: &Value,
    rid: &Value,
) -> Result<()> {
    let items: Vec<MediaInfo> = payload
        .get("items")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|it| it.get("media").and_then(media_info_from))
                .collect()
        })
        .unwrap_or_default();
    let started_playing = {
        let mut st = shared.state.lock().await;
        match st.session.as_mut() {
            Some(s) => {
                let was_empty = s.queue.is_empty();
                s.queue.extend(items);
                if was_empty && !s.queue.is_empty() {
                    s.queue_index = 0;
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    };
    if started_playing {
        play_queue_item(shared, true).await?;
    }
    respond_media_status(tx, msg, shared, rid, 0).await
}

/// Map our player state onto the Cast `playerState` string.
fn player_state_cast(state: PlayerState) -> &'static str {
    match state {
        PlayerState::Idle | PlayerState::Ended => "IDLE",
        PlayerState::Loading | PlayerState::Buffering => "BUFFERING",
        PlayerState::Playing => "PLAYING",
        PlayerState::Paused => "PAUSED",
    }
}

/// The schemes a sender may ask the receiver to open. `https` is rare on a local network but the protocol
/// allows it; everything else - a local path, `file:`, `data:`, an option-looking string - is not a cast.
fn playable(url: &str) -> bool {
    let head = url.as_bytes();
    head.get(..7)
        .is_some_and(|h| h.eq_ignore_ascii_case(b"http://"))
        || head
            .get(..8)
            .is_some_and(|h| h.eq_ignore_ascii_case(b"https://"))
}

#[cfg(test)]
mod tests {
    use super::playable;

    #[test]
    fn a_stream_from_the_network_is_playable() {
        assert!(playable("http://192.168.1.7:8123/movie.mp4"));
        assert!(playable("https://example.com/a.m3u8"));
        assert!(playable("HTTP://EXAMPLE.COM/x"));
    }

    #[test]
    fn anything_that_names_the_host_is_not() {
        for url in [
            "",
            "/Users/me/movie.mp4",
            "file:///etc/passwd",
            "data:text/plain,hello",
            "rtsp://camera.local/stream",
            "--script=/tmp/evil.lua",
            "https:/one-slash-too-few",
        ] {
            assert!(!playable(url), "{url} should not play");
        }
    }
}
