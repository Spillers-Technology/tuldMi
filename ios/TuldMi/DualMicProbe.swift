import AVFoundation
import Foundation

/// A short, foreground-only route test. Its CAF is protected and never enters the visit vault.
@MainActor final class DualMicProbe {
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("tuldmi-mic-test", isDirectory: true)
    private var recorder: AVAudioRecorder?
    private var preparing: Task<Void, Never>?
    private var timer: Timer?
    private var ports: [String] = []
    private var names = ["Phone microphone", "Headset microphone"]
    private var levels: [Double] = [0, 0]
    private var clips: [AVAudioPCMBuffer] = []
    private var player: (AVAudioEngine, AVAudioPlayerNode)?
    private var state = "idle"
    private var message: String?
    private var channelCount = 2
    private var detectedChannels = 2
    private var receiverTest = false

    var busy: Bool { recorder != nil || preparing != nil }

    init() { try? FileManager.default.removeItem(at: folder) }

    static func isReceiver(_ port: AVAudioSessionPortDescription) -> Bool {
        [.usbAudio, .lineIn, .headsetMic].contains(port.portType)
    }

    func start(receiver: Bool, selected: String?, update: @escaping () -> Void) {
        guard !busy else { return }
        clear()
        receiverTest = receiver
        state = "starting"
        preparing = Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.preparing = nil; update() }
            do {
                let assignments = try await self.configure(receiver: receiver, selected: selected)
                try Task.checkCancellation()
                self.beginCapture(assignments: assignments, update: update)
            } catch is CancellationError {
                self.releaseCapture()
            } catch {
                if Task.isCancelled { self.releaseCapture() }
                else { self.fail(error.localizedDescription) }
            }
        }
    }

    private struct RoutingError: LocalizedError {
        let errorDescription: String?
        init(_ message: String) { errorDescription = message }
    }

    private func configure(receiver: Bool, selected: String?) async throws -> [AVAudioSessionChannelDescription] {
        let audio = AVAudioSession.sharedInstance()
        if receiver {
            try audio.setCategory(.record, mode: .default)
            try audio.setActive(true)
            let candidates = (audio.availableInputs ?? []).filter(Self.isReceiver)
            guard let input = candidates.first(where: { $0.uid == selected }) ?? (candidates.count == 1 ? candidates.first : nil)
            else { throw RoutingError("Connect one USB or Lightning receiver, or select it in the microphone picker.") }
            try audio.setPreferredInput(input)
            let deadline = ContinuousClock.now + .seconds(3)
            while audio.currentRoute.inputs.first?.uid != input.uid && ContinuousClock.now < deadline {
                try await Task.sleep(for: .milliseconds(75))
            }
            guard let active = audio.currentRoute.inputs.first, active.uid == input.uid,
                  let advertised = active.channels, !advertised.isEmpty
            else { throw RoutingError("The receiver did not provide an active audio input.") }
            ports = [active.uid]
            detectedChannels = advertised.count
            channelCount = min(2, detectedChannels)
            names = channelCount == 1 ? ["\(active.portName) · Mono", "Right channel"] :
                ["\(active.portName) · Left", "\(active.portName) · Right"]
            return Array(advertised.prefix(channelCount))
        }
        guard #available(iOS 26.2, *) else {
            throw RoutingError("The phone-and-headset test needs iOS 26.2 or later.")
        }
        try audio.setCategory(.multiRoute, mode: .dualRoute, options: .allowBluetoothHFP)
        try audio.setActive(true)
        let deadline = ContinuousClock.now + .seconds(2)
        let headsetTypes: [AVAudioSession.Port] = [.bluetoothHFP, .bluetoothLE, .headsetMic, .headphones]
        repeat {
            let inputs = audio.currentRoute.inputs
            if let phone = inputs.first(where: { $0.portType == .builtInMic }),
               let headset = inputs.first(where: { headsetTypes.contains($0.portType) }),
               let phoneChannel = phone.channels?.first, let headsetChannel = headset.channels?.first,
               phoneChannel.owningPortUID != headsetChannel.owningPortUID {
                ports = [phone.uid, headset.uid]
                names = [phone.portName, headset.portName]
                return [phoneChannel, headsetChannel]
            }
            try await Task.sleep(for: .milliseconds(75))
        } while ContinuousClock.now < deadline
        throw RoutingError("The phone and headset did not expose two separate input ports. Connect a headset with a microphone and retry.")
    }

    private func beginCapture(assignments: [AVAudioSessionChannelDescription], update: @escaping () -> Void) {
        let audio = AVAudioSession.sharedInstance()
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                attributes: [.protectionKey: FileProtectionType.complete])
            let file = folder.appendingPathComponent("sample.caf")
            let settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: audio.sampleRate, AVNumberOfChannelsKey: channelCount, AVLinearPCMBitDepthKey: 16]
            let recording = try AVAudioRecorder(url: file, settings: settings)
            recording.channelAssignments = assignments
            recording.isMeteringEnabled = true
            guard recording.prepareToRecord() else { throw VisitFailure.unavailable }
            try FileManager.default.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: file.path)
            guard recording.record(forDuration: 15) else { throw VisitFailure.unavailable }
            recorder = recording
            state = "recording"
            message = receiverTest ? "Receiver reports \(detectedChannels) input \(detectedChannels == 1 ? "channel" : "channels"). Speak into each transmitter in turn." : "Speak near each microphone in turn."
            timer = Timer.scheduledTimer(withTimeInterval: 0.15, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let recorder = self.recorder else { return }
                    if !self.connected() {
                        self.fail("The audio route changed. Reconnect both microphones and try again.")
                    } else if !recorder.isRecording {
                        self.stop()
                    } else {
                        recorder.updateMeters()
                        self.levels = (0..<2).map { $0 < self.channelCount ? pow(10, Double(recorder.averagePower(forChannel: $0)) / 40) : 0 }
                    }
                    update()
                }
            }
        } catch {
            fail("The device could not start recording from the selected input channels.")
        }
    }

    private func connected() -> Bool {
        let inputs = AVAudioSession.sharedInstance().currentRoute.inputs.map(\.uid)
        return !ports.isEmpty && ports.allSatisfy { inputs.contains($0) }
    }

    func routeChanged() {
        if recorder != nil && !connected() { fail("The audio route changed. Reconnect the microphones and try again.") }
    }

    func stop() {
        guard let recorder else { clear(); return }
        if !connected() { fail("The audio route changed during the test."); return }
        let url = recorder.url
        releaseCapture()
        defer { try? FileManager.default.removeItem(at: folder) }
        do {
            let file = try AVAudioFile(forReading: url, commonFormat: .pcmFormatFloat32, interleaved: false)
            guard Int(file.processingFormat.channelCount) == channelCount, file.length > 0,
                  file.length <= Int64(file.processingFormat.sampleRate * 16),
                  let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)),
                  let mono = AVAudioFormat(standardFormatWithSampleRate: file.processingFormat.sampleRate, channels: 1)
            else { throw VisitFailure.unavailable }
            try file.read(into: buffer)
            guard let channels = buffer.floatChannelData else { throw VisitFailure.unavailable }
            let frames = Int(buffer.frameLength)
            var energy = [0.0, 0.0]
            var product = 0.0
            if channelCount == 2 {
                for frame in 0..<frames {
                    let a = Double(channels[0][frame]), b = Double(channels[1][frame])
                    energy[0] += a * a
                    energy[1] += b * b
                    product += a * b
                }
            }
            let audible = energy.allSatisfy { $0 / Double(max(1, frames)) > 0.000_001 }
            let duplicate = audible && abs(product) / sqrt(energy[0] * energy[1]) >= 0.999
            guard frames > Int(mono.sampleRate / 4), channelCount == 1 || audible && (!duplicate || receiverTest) else {
                fail("One input was silent, the feeds matched, or the sample was too short. Try speaking close to each microphone.")
                return
            }
            let replayCount = duplicate ? 1 : channelCount
            clips = try (0..<replayCount).map { channel in
                guard let clip = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: buffer.frameLength),
                      let samples = clip.floatChannelData?[0] else { throw VisitFailure.unavailable }
                clip.frameLength = buffer.frameLength
                samples.update(from: channels[channel], count: frames)
                return clip
            }
            state = "complete"
            if channelCount == 1 {
                message = "The receiver exposes one audio channel. Any microphones mixed by the receiver are recorded together."
            } else if duplicate {
                message = "Left and right appear duplicated. Set the receiver to split or stereo mode and test again."
            } else {
                message = "Replay each feed to check which microphone picked up each phrase."
            }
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
        preparing?.cancel()
        stopPlayback()
        if recorder != nil { releaseCapture() }
        clips.removeAll()
        ports.removeAll()
        names = ["Phone microphone", "Headset microphone"]
        channelCount = 2
        detectedChannels = 2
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
        ["state": state, "message": message as Any? ?? NSNull(), "channels": channelCount,
         "detectedChannels": detectedChannels, "canReplay": !clips.isEmpty, "canReplaySecond": clips.count == 2,
         "phone": ["name": names[0], "level": levels[0]], "headset": ["name": names[1], "level": levels[1]]]
    }
}
