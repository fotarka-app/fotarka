// How a file goes to the computer, and the engine that packs it.
import CryptoKit
import Foundation
import os

enum Way: String, Codable, CaseIterable, Identifiable {
    case automatic, least, fastest
    var id: String { rawValue }
    var title: String { ["automatic": "Automatic", "least": "Least data", "fastest": "Fastest for the phone"][rawValue]! }
    var words: String {
        switch self {
        case .automatic: return "Each file goes the quicker way: packed here first, or as it is."
        case .least: return "Files are packed here before they are sent. Best for slow connections and for a phone's hotspot."
        case .fastest: return "Files are sent as they are, and the computer packs them. This saves the battery."
        }
    }
}

struct Choices: Codable, Equatable {
    var way = Way.automatic
    var computerChecks = true       // the computer restores and compares; otherwise this is done here as well, before sending
    var skipKnown = true            // files that the computer has already aren't sent again
    var cloud = false               // also what is only in iCloud
    var edits = true                // also edited versions
}

/// Where files go on the computer: into folders for this device and for the date, or exactly into one that was chosen.
struct Goal: Codable, Equatable {
    var path: [String]?             // the names that lead there from the computer's main folder; none at all: the computer sorts them itself
    var fill = true                 // what the computer has in another folder already also gets a place there, without being sent
    var recent: [[String]] = []

    var title: String { Goal.title(path) }
    static func title(_ p: [String]?) -> String { p.map { $0.isEmpty ? "Main folder" : $0.joined(separator: " / ") } ?? "Automatic" }

    mutating func choose(_ p: [String]?) {
        path = p
        if let p, !p.isEmpty { recent = Array(([p] + recent.filter { $0 != p }).prefix(6)) }
    }
}

/// Learns while it works how much smaller each kind of file gets, how fast this device packs it, and how fast the connection is.
struct Plan {
    struct Kind { var size = 0.0, packed = 0.0, seconds = 0.0 }
    private(set) var kinds: [String: Kind] = [:]
    private(set) var network = 0.0  // bytes per second, 0 as long as it isn't known

    /// What is known before the first file: how much is left of it, and millions of bytes per second.
    private static let before: [String: (left: Double, speed: Double)] = [
        "jpg": (0.85, 5), "dng": (0.85, 10), "png": (0.75, 4), "mov": (0.93, 3), "mp4": (0.93, 3), "tif": (0.6, 15), "other": (0.9, 6)]
    /// These are so well compressed that nothing can be gained.
    private static let never: Set<String> = ["heic", "heif", "hif", "avif", "webp", "jxl", "jp2", "aae", "plist", "zip", "fka", "arwz", "m4a", "mp3", "aac", "7z", "rar", "gz"]

    static func kind(_ name: String) -> String {
        let e = (name as NSString).pathExtension.lowercased()
        return ["jpeg": "jpg", "jpe": "jpg", "tiff": "tif", "m4v": "mp4", "qt": "mov"][e] ?? e
    }

    func expected(_ kind: String) -> (left: Double, speed: Double) {
        let b = Plan.before[kind] ?? Plan.before["other"]!, k = kinds[kind] ?? Kind()
        // What was expected counts as much as 20 MB that were seen.
        let w = 20e6, seconds = k.seconds + w / (b.speed * 1e6)
        return ((k.packed + w * b.left) / (k.size + w), (k.size + w) / seconds)
    }

    mutating func packed(_ kind: String, size: Int64, left: Int64, seconds: Double) {
        kinds[kind, default: Kind()].size += Double(size)
        kinds[kind]!.packed += Double(left)
        kinds[kind]!.seconds += seconds
    }

    mutating func sent(_ bytes: Int64, seconds: Double) {
        guard bytes > 200_000, seconds > 0.001 else { return }
        let v = Double(bytes) / seconds
        network = network == 0 ? v : network * 0.7 + v * 0.3
    }

    /// Should this file be packed here? Packing and sending go on at the same time, so the slower of the two counts.
    func packHere(_ name: String, size: Int64, way: Way) -> Bool {
        let k = Plan.kind(name)
        if way == .fastest || size < 4096 || Plan.never.contains(k) { return false }
        let e = expected(k)
        if way == .least { return e.left < 0.985 }
        return network > 0 && e.left < 0.97 && e.speed > network * 1.1
    }
}

/// The engine works on one file at a time, with all of the processor.
enum Engine {
    private static let queue = DispatchQueue(label: "engine", qos: .userInitiated)

    /// How many parts of the processor may work at once: 0 for all, nil if nothing should be packed here now.
    /// iOS ends an app that takes too much memory. A video of 4K needs about 400 MB, and 200 more for every part.
    static func threads(hot: Bool) -> UInt32? {
        #if os(iOS) && !targetEnvironment(simulator)
        let n = fitting(Int(os_proc_available_memory()), cores: ProcessInfo.processInfo.activeProcessorCount)
        #else
        let n: UInt32? = 0
        #endif
        return n.map { hot ? ($0 == 0 ? 2 : min($0, 2)) : $0 }
    }
    static func fitting(_ free: Int, cores: Int) -> UInt32? {
        let n = (free - 400_000_000) / 200_000_000
        return n < 1 ? nil : UInt32(min(n, cores))
    }

    /// The packed file in `folder`, or nil if it wouldn't be smaller.
    static func pack(_ file: URL, to folder: URL, trust: Bool, threads: UInt32 = 0) async throws -> URL? {
        let (code, text) = await run("pack", file, folder, trust, threads)
        switch code {
        case 0: return URL(fileURLWithPath: text)
        case 1: return nil
        default: throw Trouble.other(text)
        }
    }

    static func run(_ mode: String, _ file: URL, _ folder: URL, _ trust: Bool, _ threads: UInt32) async -> (Int32, String) {
        let over = Flag()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { c in
                queue.async {
                    var room = [CChar](repeating: 0, count: 4096)
                    let code = over.on ? 2 : fotarka_do(mode, file.path, folder.path, threads, trust, &room, room.count)
                    c.resume(returning: (code, String(cString: room)))
                }
            }
        } onCancel: {
            over.on = true
            fotarka_stop()
        }
    }

    private final class Flag: @unchecked Sendable { var on = false }
}

func checksum(_ file: URL) throws -> String {
    let f = try FileHandle(forReadingFrom: file)
    defer { try? f.close() }
    var h = SHA256()
    while try autoreleasepool(invoking: {
        try Task.checkCancellation()
        guard let d = try f.read(upToCount: 4 << 20), !d.isEmpty else { return false }
        h.update(data: d)
        return true
    }) {}
    return h.finalize().map { String(format: "%02x", $0) }.joined()
}
