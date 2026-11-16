//! Throwaway spike (step 9): does the LiveKit Rust SDK build and carry (encrypted) audio here?
//!
//! voice-cli tone   <room> [key]  publishes a 440 Hz tone (NativeAudioSource)
//! voice-cli listen <room> [key]  prints the received audio level (NativeAudioStream)
//! voice-cli devices              opens the platform audio device module, lists devices
//!
//! Env: LK_URL (ws://localhost:7880), LK_KEY / LK_SECRET (livekit-server --dev: devkey / secret).

use futures::StreamExt;
use livekit::e2ee::{EncryptionType, E2eeOptions, key_provider::{KeyProvider, KeyProviderOptions}};
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource, native::NativeAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use livekit_token::{AccessToken, VideoGrants};
use std::time::{Duration, Instant};

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn token(room: &str, identity: &str) -> String {
    AccessToken::with_api_key(&env("LK_KEY", "devkey"), &env("LK_SECRET", "secret"))
        .with_identity(identity)
        .with_grants(VideoGrants { room_join: true, room: room.into(), ..Default::default() })
        .to_jwt()
        .expect("token")
}

async fn connect(room: &str, who: &str, key: Option<&String>) -> (Room, tokio::sync::mpsc::UnboundedReceiver<RoomEvent>) {
    let mut options = RoomOptions::default();
    options.encryption = key.map(|k| E2eeOptions {
        encryption_type: EncryptionType::Gcm,
        key_provider: KeyProvider::with_shared_key(KeyProviderOptions::default(), k.clone().into_bytes()),
    });
    let url = env("LK_URL", "ws://localhost:7880");
    let started = Instant::now();
    let (room, events) = Room::connect(&url, &token(room, who), options).await.expect("connect");
    println!("[{who}] connected in {:?}, e2ee={}", started.elapsed(), key.is_some());
    (room, events)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let key = args.get(3);
    match args.get(1).map(String::as_str) {
        Some("tone") => {
            let (room, _events) = connect(&args[2], "tone", key).await;
            let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
            let track = LocalAudioTrack::create_audio_track("tone", RtcAudioSource::Native(source.clone()));
            let options = TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() };
            room.local_participant().publish_track(LocalTrack::Audio(track), options).await.expect("publish");
            println!("[tone] publishing 440 Hz");
            let mut t = 0u64;
            loop {
                // 10 ms frames.
                let data: Vec<i16> = (0..480)
                    .map(|i| {
                        let s = (t + i) as f64 / 48_000.0;
                        ((s * 440.0 * std::f64::consts::TAU).sin() * 8000.0) as i16
                    })
                    .collect();
                t += 480;
                let frame = AudioFrame { data: data.into(), sample_rate: 48_000, num_channels: 1, samples_per_channel: 480 };
                source.capture_frame(&frame).await.expect("capture");
            }
        }
        Some("listen") => {
            let (_room, mut events) = connect(&args[2], "listen", key).await;
            while let Some(event) = events.recv().await {
                match event {
                    RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(track), participant, .. } => {
                        println!("[listen] subscribed to {}", participant.identity());
                        let mut stream = NativeAudioStream::new(track.rtc_track(), 48_000, 1);
                        tokio::spawn(async move {
                            let (mut sum, mut n, mut last) = (0f64, 0u64, Instant::now());
                            while let Some(frame) = stream.next().await {
                                for s in frame.data.iter() {
                                    sum += (*s as f64) * (*s as f64);
                                }
                                n += frame.data.len() as u64;
                                if last.elapsed() > Duration::from_secs(1) {
                                    println!("[listen] rms {:.0} over {n} samples", (sum / n.max(1) as f64).sqrt());
                                    (sum, n, last) = (0.0, 0, Instant::now());
                                }
                            }
                        });
                    }
                    RoomEvent::ParticipantEncryptionStatusChanged { participant, is_encrypted } => {
                        println!("[listen] {} encrypted={is_encrypted}", participant.identity());
                    }
                    RoomEvent::E2eeStateChanged { participant, state } => {
                        println!("[listen] e2ee {} {state:?}", participant.identity());
                    }
                    RoomEvent::ParticipantConnected(p) => println!("[listen] joined: {}", p.identity()),
                    _ => {}
                }
            }
        }
        Some("mic") => {
            // The platform device module: real microphone in, remote audio out to the speakers.
            let audio = livekit::PlatformAudio::new().expect("platform audio");
            let (room, mut events) = connect(&args[2], "mic", key).await;
            let track = LocalAudioTrack::create_audio_track("mic", audio.rtc_source());
            let options = TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() };
            room.local_participant().publish_track(LocalTrack::Audio(track), options).await.expect("publish");
            println!("[mic] publishing the microphone");
            while let Some(event) = events.recv().await {
                if let RoomEvent::ActiveSpeakersChanged { speakers } = event {
                    let ids: Vec<String> = speakers.iter().map(|p| p.identity().to_string()).collect();
                    println!("[mic] speaking: {ids:?}");
                }
            }
        }
        Some("devices") => match livekit::PlatformAudio::new() {
            Ok(audio) => {
                for d in audio.recording_devices() {
                    println!("mic: {d:?}");
                }
                for d in audio.playout_devices() {
                    println!("out: {d:?}");
                }
                println!("hardware aec: {}", audio.is_hardware_aec_available());
            }
            Err(e) => println!("PlatformAudio failed: {e}"),
        },
        _ => eprintln!("usage: voice-cli tone|listen <room> [key] | devices"),
    }
}
