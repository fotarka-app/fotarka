// The photo library: which files belong to a photo or video, and reading them exactly as they are.
import Foundation
import Photos

enum Library {
    static var allowed: Bool { [.authorized, .limited].contains(PHPhotoLibrary.authorizationStatus(for: .readWrite)) }
    static var limited: Bool { PHPhotoLibrary.authorizationStatus(for: .readWrite) == .limited }

    static func ask() async -> Bool {
        let s = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        return s == .authorized || s == .limited
    }

    static func all(_ album: PHAssetCollection? = nil) -> PHFetchResult<PHAsset> {
        let o = PHFetchOptions()
        o.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        o.includeHiddenAssets = false
        o.includeAllBurstAssets = true
        o.includeAssetSourceTypes = [.typeUserLibrary, .typeCloudShared, .typeiTunesSynced]
        return album.map { PHAsset.fetchAssets(in: $0, options: o) } ?? PHAsset.fetchAssets(with: o)
    }

    /// All files of a photo or video, with the names that they get on the computer.
    static func files(_ a: PHAsset, edits: Bool) -> [(PHAssetResource, String)] {
        let all = PHAssetResource.assetResources(for: a)
        let first = all.first { [.photo, .video, .audio].contains($0.type) } ?? all.first
        let stem = ((first?.originalFilename ?? "file") as NSString).deletingPathExtension
        var used = Set<String>()
        return all.compactMap { r in
            let end = (r.originalFilename as NSString).pathExtension, with = { (s: String) in stem + s + (end.isEmpty ? "" : "." + end) }
            var name: String
            switch r.type {
            case .photo, .video, .audio, .alternatePhoto: name = r.originalFilename
            case .pairedVideo: name = with("")
            case .fullSizePhoto, .fullSizeVideo, .fullSizePairedVideo: name = with(" (edited)")
            case .adjustmentData: name = stem + ".AAE"
            case .adjustmentBasePhoto, .adjustmentBaseVideo, .adjustmentBasePairedVideo: name = with(" (before the edit)")
            default: return nil // (previews that the system can make again)
            }
            if !edits, ![.photo, .video, .audio, .alternatePhoto, .pairedVideo].contains(r.type) { return nil }
            let plain = name as NSString
            var k = 2
            while used.contains(name.lowercased()) { name = "\(plain.deletingPathExtension) \(k).\(plain.pathExtension)"; k += 1 }
            used.insert(name.lowercased())
            return (r, name)
        }
    }

    static func size(_ r: PHAssetResource) -> Int64 { (r.value(forKey: "fileSize") as? NSNumber)?.int64Value ?? 0 }

    static func pieces(_ a: PHAsset, _ c: Choices) -> [Piece] {
        files(a, edits: c.edits).map { r, name in
            Piece(id: a.localIdentifier + "/" + name, owner: a.localIdentifier, name: name, date: a.creationDate, size: size(r)) { to in try await read(r, to, cloud: c.cloud) }
        }
    }

    /// The file itself, byte by byte, without anything being converted.
    static func read(_ r: PHAssetResource, _ to: URL, cloud: Bool) async throws {
        FileManager.default.createFile(atPath: to.path, contents: nil)
        let f = try FileHandle(forWritingTo: to), o = PHAssetResourceRequestOptions(), job = Job()
        defer { try? f.close() }
        o.isNetworkAccessAllowed = cloud
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
                job.start(PHAssetResourceManager.default().requestData(for: r, options: o) { d in
                    if job.wrong == nil { do { try f.write(contentsOf: d) } catch { job.wrong = error; job.stop() } }
                } completionHandler: { e in
                    if let w = job.wrong { c.resume(throwing: w) } else if let e {
                        let code = (e as? PHPhotosError)?.code
                        let why: Error = code == .networkAccessRequired ? Trouble.cloud : code == .userCancelled ? CancellationError() as Error : Trouble.other("The photo library can't give this file: \(e.localizedDescription)")
                        c.resume(throwing: why)
                    } else { c.resume() }
                })
            }
        } onCancel: { job.stop() }
        try Task.checkCancellation()
    }

    private final class Job: @unchecked Sendable {
        private let lock = NSLock()
        private var id: PHAssetResourceDataRequestID?, over = false
        var wrong: Error?
        func start(_ n: PHAssetResourceDataRequestID) { lock.withLock { id = n; if over { PHAssetResourceManager.default().cancelDataRequest(n) } } }
        func stop() { lock.withLock { over = true; if let id { PHAssetResourceManager.default().cancelDataRequest(id) } } }
    }

    static func delete(_ all: [PHAsset]) async -> Bool {
        do { try await PHPhotoLibrary.shared().performChanges { PHAssetChangeRequest.deleteAssets(all as NSArray) }; return true } catch { return false }
    }
}

/// What a computer has of this library. This is what "new" means, and only what is in here can be deleted.
struct Ledger: Codable {
    struct File: Codable, Equatable { var size: Int64, sha: String }
    struct Entry: Codable { var changed: Double, files: [String: File], there: Set<String> }
    var entries: [String: Entry] = [:]

    func has(_ a: PHAsset, _ computer: String) -> Bool {
        guard let e = entries[a.localIdentifier] else { return false }
        return e.there.contains(computer) && abs(e.changed - (a.modificationDate?.timeIntervalSince1970 ?? 0)) < 1
    }

    mutating func add(_ id: String, changed: Double, _ files: [String: File], _ computer: String) {
        let old = entries[id]
        entries[id] = Entry(changed: changed, files: files, there: (old.map { abs($0.changed - changed) < 1 && $0.files == files ? $0.there : [] } ?? []).union([computer]))
    }
}
