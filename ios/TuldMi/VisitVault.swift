import CryptoKit
import Foundation
import Security

struct PhoneSegment: Codable {
    let id: Int64
    let offsetMs: Int64
    let durationMs: Int64
    var status = "queued"
    var text: String?
}

struct PhoneVisit: Codable {
    let id: Int64
    let transferId: UUID
    let startedAt: Int64
    var endedAt: Int64?
    var interrupted = false
    var segments: [PhoneSegment] = []

    var savedThrough: Int64 {
        startedAt + (segments.last.map { $0.offsetMs + $0.durationMs } ?? 0)
    }
}

enum VisitFailure: Error {
    case unavailable, invalid
}

final class VisitVault {
    let root: URL
    let model: URL
    private let key: SymmetricKey
    private let manager = FileManager.default
    private let protection: Data.WritingOptions = [.atomic, .completeFileProtectionUntilFirstUserAuthentication]

    init() throws {
        var root = try FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
        ).appendingPathComponent("tuldMi", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true, attributes: [
            .protectionKey: FileProtectionType.completeUntilFirstUserAuthentication,
        ])
        try root.setResourceValues(URLResourceValues.excludedFromBackup())
        self.root = root
        self.model = root.appendingPathComponent("ggml-tiny.en.bin")
        let folders = try FileManager.default.contentsOfDirectory(atPath: root.path)
        let existing = folders.contains { UUID(uuidString: $0) != nil }
        self.key = try Self.loadKey(existingVisits: existing)
    }

    private static func loadKey(existingVisits: Bool) throws -> SymmetricKey {
        let identity: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "us.spillerstech.tuldmi.visits",
            kSecAttrAccount as String: "vault-v1",
        ]
        var lookup = identity
        lookup[kSecReturnData as String] = true
        lookup[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(lookup as CFDictionary, &result)
        if status == errSecSuccess, let data = result as? Data, data.count == 32 {
            return SymmetricKey(data: data)
        }
        guard status == errSecItemNotFound, !existingVisits else { throw VisitFailure.unavailable }
        let key = SymmetricKey(size: .bits256)
        var item = identity
        item[kSecValueData as String] = key.withUnsafeBytes { Data($0) }
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw VisitFailure.unavailable }
        return key
    }

    private func directory(_ id: UUID) -> URL {
        root.appendingPathComponent(id.uuidString, isDirectory: true)
    }

    private func write(_ data: Data, visit: UUID, name: String) throws {
        let folder = directory(visit)
        try manager.createDirectory(at: folder, withIntermediateDirectories: true)
        let label = Data("\(visit.uuidString)/\(name)".utf8)
        let encrypted = try AES.GCM.seal(data, using: key, authenticating: label)
        guard let combined = encrypted.combined else { throw VisitFailure.unavailable }
        try combined.write(to: folder.appendingPathComponent(name), options: protection)
    }

    private func read(_ visit: UUID, name: String) throws -> Data {
        let label = Data("\(visit.uuidString)/\(name)".utf8)
        let sealed = try Data(contentsOf: directory(visit).appendingPathComponent(name))
        return try AES.GCM.open(AES.GCM.SealedBox(combined: sealed), using: key, authenticating: label)
    }

    func load() throws -> [PhoneVisit] {
        let folders = try manager.contentsOfDirectory(atPath: root.path)
        return try folders.compactMap { folder in
            guard let id = UUID(uuidString: folder) else { return nil }
            let path = directory(id)
            if !manager.fileExists(atPath: path.appendingPathComponent("visit").path),
               try manager.contentsOfDirectory(atPath: path.path).isEmpty {
                try manager.removeItem(at: path)
                return nil
            }
            var visit = try JSONDecoder().decode(PhoneVisit.self, from: read(id, name: "visit"))
            guard visit.transferId == id else { throw VisitFailure.invalid }
            if visit.endedAt == nil {
                visit.endedAt = visit.savedThrough
                visit.interrupted = true
                try save(visit)
            }
            return visit
        }
    }

    func save(_ visit: PhoneVisit) throws {
        try write(JSONEncoder().encode(visit), visit: visit.transferId, name: "visit")
    }

    func append(_ clip: PhoneSegment, opus: Data, visit: PhoneVisit) throws -> PhoneVisit {
        let name = "clip-\(clip.id)"
        try write(opus, visit: visit.transferId, name: name)
        do {
            var updated = visit
            updated.segments.append(clip)
            try save(updated)
            return updated
        } catch {
            try? manager.removeItem(at: directory(visit.transferId).appendingPathComponent(name))
            throw error
        }
    }

    func audio(_ clip: PhoneSegment, visit: PhoneVisit) throws -> Data {
        try read(visit.transferId, name: "clip-\(clip.id)")
    }

    func remove(_ visit: PhoneVisit) throws {
        try manager.removeItem(at: directory(visit.transferId))
    }

    func bundle(_ visit: PhoneVisit) throws -> Data {
        struct Clip: Encodable {
            let offsetMs: Int64
            let durationMs: Int64
            let opus: Data
        }
        struct Transfer: Encodable {
            let version = 1
            let id: UUID
            let startedAtMs: Int64
            let endedAtMs: Int64
            let clips: [Clip]
        }
        guard let end = visit.endedAt, !visit.segments.isEmpty, visit.segments.count <= 2048 else {
            throw VisitFailure.invalid
        }
        var bytes = 0
        let clips = try visit.segments.map { clip in
            let opus = try audio(clip, visit: visit)
            bytes += (opus.count + 2) / 3 * 4 + 96
            guard bytes <= 24 * 1024 * 1024 - 256 else { throw VisitFailure.invalid }
            return Clip(offsetMs: clip.offsetMs, durationMs: clip.durationMs, opus: opus)
        }
        return try JSONEncoder().encode(Transfer(
            id: visit.transferId, startedAtMs: visit.startedAt, endedAtMs: end, clips: clips
        ))
    }
}

extension URLResourceValues {
    static func excludedFromBackup() -> URLResourceValues {
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        return values
    }
}
