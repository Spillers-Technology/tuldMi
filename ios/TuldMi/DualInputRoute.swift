import AVFoundation

@MainActor struct DualInputRoute {
    let ports: [AVAudioSessionPortDescription]
    let inputs: [AVAudioSessionChannelDescription]

    static let headsets: [AVAudioSession.Port] = [.bluetoothHFP, .bluetoothLE, .headsetMic, .headphones]

    static func isReceiver(_ port: AVAudioSessionPortDescription) -> Bool {
        [.usbAudio, .lineIn, .headsetMic].contains(port.portType)
    }

    static func open(receiver: Bool, selected: String?, pinned: [String] = []) async throws -> DualInputRoute {
        let audio = AVAudioSession.sharedInstance()
        if receiver {
            try audio.setCategory(.record, mode: .default)
        } else {
            guard #available(iOS 26.2, *) else {
                throw RouteError(message: "Phone and headset capture needs iOS 26.2 or later.")
            }
            try audio.setCategory(.multiRoute, mode: .dualRoute, options: .allowBluetoothHFP)
        }
        try audio.setActive(true)
        if receiver {
            let available = (audio.availableInputs ?? []).filter(isReceiver)
            let automatic = selected == nil || selected == "system"
            guard let port = available.first(where: { $0.uid == selected }) ?? (automatic && available.count == 1 ? available.first : nil) else {
                throw RouteError(message: "Connect the selected audio receiver or choose an available input.")
            }
            try audio.setPreferredInput(port)
            let deadline = ContinuousClock.now + .seconds(3)
            repeat {
                if let active = audio.currentRoute.inputs.first, active.uid == port.uid,
                   let inputs = active.channels, !inputs.isEmpty {
                    return DualInputRoute(ports: [active], inputs: inputs)
                }
                try await Task.sleep(for: .milliseconds(75))
            } while ContinuousClock.now < deadline
            throw RouteError(message: "The receiver did not provide an active audio input.")
        }
        let deadline = ContinuousClock.now + .seconds(3)
        repeat {
            let ports = audio.currentRoute.inputs
            if let phone = ports.first(where: { $0.portType == .builtInMic && (pinned.isEmpty || $0.uid == pinned.first) }),
               let headset = ports.first(where: { headsets.contains($0.portType) && (pinned.isEmpty || $0.uid == pinned.last) }),
               let a = phone.channels?.first, let b = headset.channels?.first, a.owningPortUID != b.owningPortUID {
                return DualInputRoute(ports: [phone, headset], inputs: [a, b])
            }
            try await Task.sleep(for: .milliseconds(75))
        } while ContinuousClock.now < deadline
        throw RouteError(message: "The phone and headset did not provide two separate input ports.")
    }

    static func channelMap(for selected: [AVAudioSessionChannelDescription]) throws -> [Int32] {
        let all = AVAudioSession.sharedInstance().currentRoute.inputs.flatMap { $0.channels ?? [] }
        return try selected.map { item in
            guard let index = all.firstIndex(where: { $0.owningPortUID == item.owningPortUID && $0.channelNumber == item.channelNumber })
            else { throw VisitFailure.unavailable }
            return Int32(index)
        }
    }
}

struct RouteError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}
