//! Real-time mpv state via IPC. Ignored by default: requires mpv installed.
//! Run with: cargo test --test player_ipc -- --ignored
use matrix_iptv_lib::config::PlayerEngine;
use matrix_iptv_lib::player::{PlaybackState, Player};
use std::time::Duration;

#[tokio::test]
#[ignore]
async fn mpv_state_transitions_loading_playing_ended() {
    // 3-second silent WAV generated locally (no network, no provider quota).
    let path = std::env::temp_dir().join(format!("matrix-iptv-test-{}.wav", std::process::id()));
    let sample_rate = 8000u32;
    let data_len = sample_rate * 3 * 2;
    let mut data = Vec::with_capacity(44 + data_len as usize);
    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&(36 + data_len).to_le_bytes());
    data.extend_from_slice(b"WAVEfmt ");
    data.extend_from_slice(&16u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes()); // PCM
    data.extend_from_slice(&1u16.to_le_bytes()); // mono
    data.extend_from_slice(&sample_rate.to_le_bytes());
    data.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    data.extend_from_slice(&2u16.to_le_bytes());
    data.extend_from_slice(&16u16.to_le_bytes());
    data.extend_from_slice(b"data");
    data.extend_from_slice(&data_len.to_le_bytes());
    data.resize(data.len() + data_len as usize, 0);
    std::fs::write(&path, data).unwrap();

    assert!(Player::mpv_version().is_some(), "mpv must be installed");
    assert!(Player::mpv_meets_minimum());

    let player = Player::new();
    let startup_task_player = player.clone();
    startup_task_player
        .play(path.to_str().unwrap(), PlayerEngine::Mpv, true, false)
        .await
        .expect("mpv should launch");

    let started = player
        .wait_for_playback(10_000)
        .await
        .expect("no playback error");
    assert!(started, "mpv should report playing via IPC");
    assert!(matches!(
        player.playback_state(),
        PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Paused
    ));

    drop(startup_task_player);
    // Allow the supervisor to finish, too. Neither clone may stop playback.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(player.is_running(), "mpv must outlive startup task handles");

    // File is 3s with keep-open=no: mpv should end and state must follow.
    let mut ended = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if matches!(player.playback_state(), PlaybackState::Ended | PlaybackState::Idle)
            && !player.is_running()
        {
            ended = true;
            break;
        }
    }
    let final_state = player.playback_state();
    player.stop();
    let _ = std::fs::remove_file(path);
    assert!(ended, "state should reach Ended after EOF, got {final_state:?}");
    assert_eq!(player.playback_state(), PlaybackState::Idle);
}

/// Plays a real network stream (URL from env, never committed) and asserts
/// the IPC state reaches Playing/Buffering, then stops cleanly.
/// Run: MATRIX_TEST_STREAM_URL='http://…' cargo test --test player_ipc -- --ignored network
#[tokio::test]
#[ignore]
async fn mpv_plays_network_stream_from_env() {
    let url = std::env::var("MATRIX_TEST_STREAM_URL")
        .expect("set MATRIX_TEST_STREAM_URL to a playable stream URL");
    let player = Player::new();
    player
        .play(&url, PlayerEngine::Mpv, false, false)
        .await
        .expect("mpv should launch");
    let started = player.wait_for_playback(20_000).await;
    let state = player.playback_state();
    player.stop();
    assert_eq!(player.playback_state(), PlaybackState::Idle);
    assert!(
        matches!(started, Ok(true)) || matches!(state, PlaybackState::Playing | PlaybackState::Buffering),
        "network stream should reach playing/buffering, got started={:?} state={:?}",
        started,
        state
    );
}
