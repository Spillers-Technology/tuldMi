import AVFoundation
import Foundation

/// A short, foreground-only route test. Its CAF is protected and never enters the visit vault.
@MainActor final class DualMicProbe {
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("tuldmi-mic-test", isDirectory: true)
    private var recorder: AVAudioRecorder?
    private var timer: Timer?
    private var ports: [String] = []
    private var names = ["Phone microphone", "Headset microphone"]
    private var levels: [Double] = [0, 0]
    private var clips: [AVAudioPCMBuffer] = []
    private var player: (AVAudioEngine, AVAudioPlayerNode)?
    private var state = "idle"
    private var message: String?

    var busy: Bool { recorder != nil }

    init() { try? FileManager.default.removeItem(at: folder) }

    func start(update: @escaping () -> Void) {
        guard !busy else { return }
        clear()
        guard #available(iOS 26.2, *) else {
            state = "unavailable"
            message = "This test needs iOS 26.2 or later. You can still choose one microphone for visits."
            return
        }
        let audio = AVAudioSession.sharedInstance()
        do {
            try audio.setCategory(.multiRoute, mode: .dualRoute, options: .allowBluetoothHFP)
            try audio.setActive(true)
            let inputs = audio.currentRoute.inputs
            let headsetTypes: [AVAudioSession.Port] = [.bluetoothHFP, .bluetoothLE, .headsetMic, .headphones]
            guard let phone = inputs.first(where: { $0.portType == .builtInMic }),
                  let headset = inputs.first(where: { headsetTypes.contains($0.portType) }),
                  let phoneChannel = phone.channels?.first, let headsetChannel = headset.channels?.first,
                  phoneChannel.owningPortUID != headsetChannel.owningPortUID else {
                fail("The phone and headset did not expose two separate input ports. Connect a headset with a microphone and retry.")
                return
            }
            ports = [phone.uid, headset.uid]
            names = [phone.portName, headset.portName]
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                attributes: [.protectionKey: FileProtectionType.complete])
            let file = folder.appendingPathComponent("sample.caf")
            let settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: audio.sampleRate, AVNumberOfChannelsKey: 2, AVLinearPCMBitDepthKey: 16]
            let recording = try AVAudioRecorder(url: file, settings: settings)
            recording.channelAssignments = [phoneChannel, headsetChannel]
            recording.isMeteringEnabled = true
            guard recording.prepareToRecord() else { throw VisitFailure.unavailable }
            try FileManager.default.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: file.path)
            guard recording.record(forDuration: 15) else { throw VisitFailure.unavailable }
            recorder = recording
            state = "recording"
            message = "Speak near each microphone in turn."
            timer = Timer.scheduledTimer(withTimeInterval: 0.15, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let recorder = self.recorder else { return }
                    if !self.connected() {
                        self.fail("The audio route changed. Reconnect both microphones and try again.")
                    } else if !recorder.isRecording {
                        self.stop()
                    } else {
                        recorder.updateMeters()
                        self.levels = (0..<2).map { pow(10, Double(recorder.averagePower(forChannel: $0)) / 40) }
                    }
                    update()
                }
            }
        } catch {
            fail("This phone and headset could not start a two-microphone test.")
        }
    }

    private func connected() -> Bool {
        let inputs = AVAudioSession.sharedInstance().currentRoute.inputs.map(\.uid)
        return ports.count == 2 && ports.allSatisfy { inputs.contains($0) }
    }

    func routeChanged() {
        if busy && !connected() { fail("The audio route changed. Reconnect both microphones and try again.") }
    }

    func stop() {
        guard let recorder else { return }
        if !connected() { fail("The audio route changed during the test."); return }
        let url = recorder.url
        releaseCapture()
        defer { try? FileManager.default.removeItem(at: folder) }
        do {
            let file = try AVAudioFile(forReading: url, commonFormat: .pcmFormatFloat32, interleaved: false)
            guard file.processingFormat.channelCount == 2, file.length > 0,
                  file.length <= Int64(file.processingFormat.sampleRate * 16),
                  let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)),
                  let mono = AVAudioFormat(standardFormatWithSampleRate: file.processingFormat.sampleRate, channels: 1)
            else { throw VisitFailure.unavailable }
            try file.read(into: buffer)
            guard let channels = buffer.floatChannelData else { throw VisitFailure.unavailable }
            let frames = Int(buffer.frameLength)
            var energy = [0.0, 0.0]
            var product = 0.0
            for frame in 0..<frames {
                let a = Double(channels[0][frame]), b = Double(channels[1][frame])
                energy[0] += a * a
                energy[1] += b * b
                product += a * b
            }
            guard frames > Int(mono.sampleRate / 4), energy.allSatisfy({ $0 / Double(frames) > 0.000_001 }),
                  abs(product) / sqrt(energy[0] * energy[1]) < 0.999 else {
                fail("One input was silent, the feeds matched, or the sample was too short. Try speaking close to each microphone.")
                return
            }
            clips = try (0..<2).map { channel in
                guard let clip = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: buffer.frameLength),
                      let samples = clip.floatChannelData?[0] else { throw VisitFailure.unavailable }
                clip.frameLength = buffer.frameLength
                samples.update(from: channels[channel], count: frames)
                return clip
            }
            state = "complete"
            message = "Replay each feed to check which microphone picked up each phrase."
        } catch {
            fail("The device didn’t produce two playable audio feeds.")
        }
    }

    func replay(_ index: Int) {
        guard clips.indices.contains(index), !busy else { return }
        stopPlayback()
        do {
            let audio = AVAudioSession.sharedInstance()
            try audio.setCategory(.playback, mode: .spokenAudio)
            try audio.setActive(true)
            let engine = AVAudioEngine()
            let node = AVAudioPlayerNode()
            let clip = clips[index]
            engine.attach(node)
            engine.connect(node, to: engine.mainMixerNode, format: clip.format)
            try engine.start()
            player = (engine, node)
            node.scheduleBuffer(clip, completionCallbackType: .dataPlayedBack) { [weak self, weak node] _ in
                DispatchQueue.main.async {
                    if let self, self.player?.1 === node { self.stopPlayback() }
                }
            }
            node.play()
        } catch {
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            message = "The test sample couldn’t play."
        }
    }

    func stopPlayback() {
        guard let (engine, node) = player else { return }
        player = nil
        node.stop()
        engine.stop()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    func clear() {
        stopPlayback()
        if busy { releaseCapture() }
        clips.removeAll()
        ports.removeAll()
        names = ["Phone microphone", "Headset microphone"]
        levels = [0, 0]
        message = nil
        state = "idle"
        try? FileManager.default.removeItem(at: folder)
    }

    private func releaseCapture() {
        timer?.invalidate()
        timer = nil
        recorder?.stop()
        recorder = nil
        levels = [0, 0]
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func fail(_ reason: String) {
        releaseCapture()
        try? FileManager.default.removeItem(at: folder)
        clips.removeAll()
        state = "unavailable"
        message = reason
    }

    func snapshot() -> [String: Any] {
        ["state": state, "message": message as Any? ?? NSNull(), "canReplay": clips.count == 2,
         "phone": ["name": names[0], "level": levels[0]], "headset": ["name": names[1], "level": levels[1]]]
    }
}
