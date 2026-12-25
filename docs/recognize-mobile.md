# Audio Recognition on Android and iOS

`sc-recognize-ffi` wraps `sc-audio-fp` with UniFFI 0.32 for Android and iOS apps. It stays pure Rust with zero C dependencies and keeps memory around 2 MB, so it runs safely both in the main app process and inside an iOS ReplayKit Broadcast Upload Extension (50 MB memory cap).

## Two integration modes

1. **`RecognizeSession`** (lightweight DSP only, no Tokio runtime):
   - Push raw PCM (`pushPcmI16` or `pushPcmF32`) at any sample rate and channel count.
   - Read live 32-band spectrum + RMS (`level()`) for UI meters.
   - Call `takeProbe(attempt)` at 3.5 s, 6.5 s and 10 s to get `{ durationMs, shazamUri, localFp }`, then `POST /recognize` using your app's HTTP stack.
2. **`RecognizeClient`** (full progressive state machine):
   - Implement `RecognizeTransport` (`sendProbe`) and `RecognizeListener` (`onEvent`).
   - Call `start()`, push PCM chunks continuously, and stop on `MATCHED`, `NO_MATCH`, or `ERROR`.

## Build bindings and binaries

### Generate Kotlin and Swift bindings

```sh
cargo build -p sc-recognize-ffi --release
cargo run -p sc-recognize-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/release/libsc_recognize_ffi.dylib \
  --language kotlin --out-dir out/kotlin
cargo run -p sc-recognize-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/release/libsc_recognize_ffi.dylib \
  --language swift --out-dir out/swift
```

### Android AAR

Package name: `dev.scnative.recognize`, shared library: `libsc_recognize_ffi.so`.

Build targets with `cargo-ndk` (minSdk 24):

```sh
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o android/src/main/jniLibs \
  build -p sc-recognize-ffi --release
```

Add runtime dependencies in `app/build.gradle.kts`:

```kotlin
dependencies {
    implementation(files("libs/sc-recognize-release.aar"))
    implementation("net.java.dev.jna:jna:5.18.1@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
}
```

### iOS XCFramework

Swift module: `ScRecognize`, FFI module: `ScRecognizeFFI`, deployment target: iOS 15+.

```sh
cargo build -p sc-recognize-ffi --release --target aarch64-apple-ios
cargo build -p sc-recognize-ffi --release --target aarch64-apple-ios-sim
cargo build -p sc-recognize-ffi --release --target x86_64-apple-ios
lipo -create \
  target/aarch64-apple-ios-sim/release/libsc_recognize_ffi.a \
  target/x86_64-apple-ios/release/libsc_recognize_ffi.a \
  -output target/libsc_recognize_ffi_sim.a
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libsc_recognize_ffi.a -headers out/swift \
  -library target/libsc_recognize_ffi_sim.a -headers out/swift \
  -output ScRecognizeFFI.xcframework
```

## Android capture (mic + system audio on Android 10+)

### Microphone

Use `AudioRecord` with `MediaRecorder.AudioSource.MIC`, `ENCODING_PCM_16BIT`, `CHANNEL_IN_MONO`, 16000 Hz or 48000 Hz, and pass each read buffer to `session.pushPcmI16(buf, sampleRate, 1u)`.

### System audio (Android 10 / API 29+)

1. Declare a foreground service with `android:foregroundServiceType="mediaProjection"` and request `MediaProjection` via `MediaProjectionManager.createScreenCaptureIntent()`.
2. Build `AudioPlaybackCaptureConfiguration` from the active `MediaProjection`:

```kotlin
val playbackConfig = AudioPlaybackCaptureConfiguration.Builder(mediaProjection)
    .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
    .addMatchingUsage(AudioAttributes.USAGE_GAME)
    .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
    .build()

val format = AudioFormat.Builder()
    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
    .setSampleRate(48_000)
    .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
    .build()

val record = AudioRecord.Builder()
    .setAudioFormat(format)
    .setBufferSizeInBytes(minBuf * 2)
    .setAudioPlaybackCaptureConfig(playbackConfig)
    .build()
```

3. Read `ShortArray` chunks on a background dispatcher and push straight into `RecognizeSession` or `RecognizeClient`:

```kotlin
val session = RecognizeSession()
record.startRecording()
val buf = ShortArray(2048)
while (capturing) {
    val read = record.read(buf, 0, buf.size)
    if (read > 0) {
        val slice = if (read == buf.size) buf.toList() else buf.copyOf(read).toList()
        val level = session.pushPcmI16(slice, 48_000u, 2u)
        onLevel(level)
    }
}
```

At 3.5 s, 6.5 s and 10 s call `session.takeProbe(attempt)` and send `{ attempt, duration_ms, locale, shazam_uri, local_fp }` to `POST /recognize`.

Note: apps that set `android:allowAudioPlaybackCapture="false"` output silence on Android's playback capture API. Fall back to the microphone when `level.rms` stays near zero.

## iOS capture (mic + ReplayKit system audio)

### Microphone (`AVAudioEngine`)

Install a tap on `engine.inputNode` and forward float frames to `RecognizeSession`:

```swift
let session = RecognizeSession()
let input = engine.inputNode
let format = input.outputFormat(forBus: 0)

input.installTap(onBus: 0, bufferSize: 2048, format: format) { buffer, _ in
    guard let channelData = buffer.floatChannelData else { return }
    let frames = Int(buffer.frameLength)
    let channels = Int(format.channelCount)
    var interleaved = [Float](repeating: 0, count: frames * channels)
    for f in 0..<frames {
        for c in 0..<channels {
            interleaved[f * channels + c] = channelData[c][f]
        }
    }
    let level = session.pushPcmF32(
        samples: interleaved,
        sampleRate: UInt32(format.sampleRate),
        channels: UInt16(channels)
    )
    onLevel(level)
}
```

### System audio (`ReplayKit` Broadcast Upload Extension)

iOS allows capturing audio from other apps through a Broadcast Upload Extension (`RPBroadcastSampleHandler`) launched from `RPSystemBroadcastPickerView`.

1. Link `ScRecognize` to the Broadcast Upload Extension target and configure a shared App Group (`group.dev.scnative.app`) between the main app and the extension.
2. Instantiate `RecognizeSession()` inside `RPBroadcastSampleHandler` (no Tokio runtime, ~2 MB RAM, well inside the 50 MB extension limit).
3. In `processSampleBuffer(_:with:)`, handle `.audioApp` buffers:

```swift
override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with type: RPSampleBufferType) {
    guard type == .audioApp else { return }
    guard let asbd = CMSampleBufferGetFormatDescription(sampleBuffer)
        .flatMap({ CMAudioFormatDescriptionGetStreamBasicDescription($0)?.pointee }) else {
        return
    }
    // Extract linear PCM Int16/Float32 bytes from CMSampleBuffer via CMSampleBufferCopyPCMDataIntoAudioBufferList
    // and push into session.pushPcmI16(...) or session.pushPcmF32(...).
    // At 3500 ms, 6500 ms, 10000 ms call session.takeProbe(attempt: attempt),
    // POST /recognize or write the probe/match into the shared App Group container,
    // and notify the main app via CFNotificationCenterPostNotification.
}
```

4. When a match arrives or after 12 seconds, write the result to the App Group container, post a Darwin notification to wake the main app UI, and call `finishBroadcastWithError(nil)` to end the broadcast cleanly.
