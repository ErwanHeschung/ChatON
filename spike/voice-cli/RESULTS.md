# Spike voix (étape 9), 2026-11-16

LiveKit Rust SDK `livekit = "=0.11.0"` (`rustls-tls-webpki-roots`), `livekit-server` v1.13.11 `--dev` en Docker.

| Point | Résultat |
|---|---|
| Build WSL (Ubuntu 26.04, clang 21.1.8 extrait sans sudo dans `~/.local/opt/clang21`, `CC`/`CXX`/`LIBCLANG_PATH`) | OK, 71 s à froid, binaire release 39 Mo |
| Build Windows MSVC (`+crt-static` dans `.cargo/config.toml`) | OK, 2 min 50 à froid, exe 30 Mo |
| Build Android aarch64 (NDK 28, `ANDROID_NDK_HOME`, linker NDK API 24) | OK, 1 min 52, binaire 33 Mo. **Pas exécuté** (pas de téléphone) |
| rustls | Un seul fournisseur (`ring`), pas de conflit avec `core` |
| Audio WSL → WSL (tonalité 440 Hz, NativeAudioSource → NativeAudioStream) | RMS ≈ 5 660 (attendu 5 657) |
| E2EE GCM, clé partagée identique | RMS ≈ 5 660, `encrypted=true`, état e2ee `Ok` |
| E2EE, mauvaise clé | RMS 0 (silence) |
| Windows → WSL, chiffré | RMS ≈ 5 660 |
| `PlatformAudio` WSL | micro « RDP Source », sortie « RDP Sink », AEC logiciel |
| `PlatformAudio` Windows | micro Yeti GX, 2 sorties, AEC matériel disponible |
| Micro réel Windows (PlatformAudio) → WSL | flux reçu, RMS 1 à 5 (pièce calme, suppression de bruit) |
| App Tauri Linux : LiveKit + WebKitGTK dans le même processus | OK, tonalité reçue (RMS ≈ 5 660), pas de plantage |

Reste à vérifier : Android à l'exécution (JNI `initialize_android_context`, permission micro, `MODE_IN_COMMUNICATION`), l'écoute à l'oreille (lecture par `PlatformAudio`), `participant_joined` pour un participant sans micro (étape 2, tests du webhook).

Rejouer : `docker run -d --rm --name lk-spike --network host livekit/livekit-server:v1.13 --dev --bind 127.0.0.1`, puis `voice-cli listen <salle> [clé]` et `voice-cli tone|mic <salle> [clé]`.
