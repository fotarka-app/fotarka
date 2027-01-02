// Choosing photos and videos, and making room once they are safe on the computer.
import AVFoundation
import Photos
import SwiftUI

struct Allow: View {
    let then: () -> Void
    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: "photo.on.rectangle.angled").font(.system(size: 46)).foregroundStyle(.tint)
            Text("Fotarka needs to read your photo library to send it to your computer.").multilineTextAlignment(.center)
            Text("It goes only there, directly and encrypted.").foregroundStyle(.secondary)
            Button("Allow access") {
                Task {
                    if PHPhotoLibrary.authorizationStatus(for: .readWrite) == .denied, let u = URL(string: UIApplication.openSettingsURLString) { await UIApplication.shared.open(u) }
                    else if await Library.ask() { then() }
                }
            }.buttonStyle(.borderedProminent)
        }.padding(40)
    }
}

struct Choose: View {
    @EnvironmentObject var model: Model
    let new: Bool
    @State private var allowed = Library.allowed
    @State private var all: [PHAsset] = []
    @State private var chosen = Set<String>()
    @State private var kind = Kind.all
    @State private var album: PHAssetCollection?
    @State private var albums: [PHAssetCollection] = []
    @State private var loading = true

    enum Kind: String, CaseIterable, Identifiable { case all = "All", photos = "Photos", videos = "Videos"; var id: String { rawValue } }
    private var shown: [PHAsset] { kind == .all ? all : all.filter { ($0.mediaType == .video) == (kind == .videos) } }

    var body: some View {
        Group {
            if !allowed { Allow { allowed = true; model.count() } } else if loading { ProgressView() } else if all.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "checkmark.circle").font(.system(size: 46)).foregroundStyle(.green)
                    Text(new ? "The computer has everything that is here." : "There are no photos here.").font(.title3)
                }
            } else { grid }
        }
        .navigationTitle(new ? "New" : album?.localizedTitle ?? "Photos and videos")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: "\(allowed) \(album?.localIdentifier ?? "") \(model.run?.going == true)") { await load() }
    }

    private func load() async {
        guard allowed else { return }
        let l = model.ledger, c = model.computer?.id ?? "", new = new, album = album
        loading = all.isEmpty
        let (a, b) = await Task.detached(priority: .userInitiated) { () -> ([PHAsset], [PHAssetCollection]) in
            var out: [PHAsset] = [], sets: [PHAssetCollection] = []
            if new { out = Model.new(l, c) } else {
                Library.all(album).enumerateObjects { a, _, _ in out.append(a) }
                for t in [PHAssetCollectionType.album, .smartAlbum] {
                    PHAssetCollection.fetchAssetCollections(with: t, subtype: .any, options: nil).enumerateObjects { s, _, _ in
                        if s.assetCollectionSubtype != .smartAlbumAllHidden, PHAsset.fetchAssets(in: s, options: nil).count > 0 { sets.append(s) }
                    }
                }
            }
            return (out, sets)
        }.value
        (all, albums, loading) = (a, b, false)
        chosen.formIntersection(a.map(\.localIdentifier))
    }

    private var grid: some View {
        ScrollView {
            if Library.limited { Text("Fotarka only sees the photos that you allowed. Settings, Privacy & Security, Photos changes this.").font(.footnote).foregroundStyle(.secondary).padding(.horizontal) }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 88, maximum: 160), spacing: 2)], spacing: 2) {
                ForEach(shown, id: \.localIdentifier) { a in
                    Tile(asset: a, on: chosen.contains(a.localIdentifier)).onTapGesture { if chosen.remove(a.localIdentifier) == nil { chosen.insert(a.localIdentifier) } }
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .principal) { Picker("Kind", selection: $kind) { ForEach(Kind.allCases) { Text($0.rawValue).tag($0) } }.pickerStyle(.segmented).frame(maxWidth: 260) }
            ToolbarItem(placement: .navigationBarTrailing) {
                if !new {
                    Menu {
                        Button("All photos") { album = nil }
                        ForEach(albums, id: \.localIdentifier) { a in Button(a.localizedTitle ?? "Album") { album = a } }
                    } label: { Label("Albums", systemImage: "rectangle.stack") }
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 8) {
                if model.goal.path != nil { Label("Save in: \(model.goal.title)", systemImage: "folder").font(.footnote).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle) }
                HStack {
                Button(chosen.isEmpty ? "Choose all" : "Choose none") { chosen = chosen.isEmpty ? Set(shown.map(\.localIdentifier)) : [] }
                Spacer()
                Button(title) {
                    let c = chosen
                    model.send(c.isEmpty ? shown : all.filter { c.contains($0.localIdentifier) })
                }
                .buttonStyle(.borderedProminent).disabled(model.run?.going == true || chosen.isEmpty && !new)
                }
            }
            .padding(12).background(.bar)
        }
    }
    private var title: String { chosen.isEmpty ? (new ? "Send all \(shown.count)" : "Send") : "Send \(chosen.count)" }
}

struct Tile: View {
    let asset: PHAsset, on: Bool
    @State private var image: UIImage?
    @State private var request: PHImageRequestID?
    private static let manager = PHCachingImageManager()

    var body: some View {
        Color(.secondarySystemBackground)
            .aspectRatio(1, contentMode: .fit)
            .overlay { if let image { Image(uiImage: image).resizable().scaledToFill() } }
            .clipped()
            .overlay(alignment: .bottomTrailing) { if asset.mediaType == .video { Text(length).font(.caption2.bold()).foregroundStyle(.white).shadow(radius: 2).padding(4) } }
            .overlay(alignment: .topLeading) { if asset.mediaSubtypes.contains(.photoLive) { Image(systemName: "livephoto").font(.caption).foregroundStyle(.white).shadow(radius: 2).padding(4) } }
            .overlay { if on { Color.accentColor.opacity(0.25) } }
            .overlay(alignment: .topTrailing) { if on { Image(systemName: "checkmark.circle.fill").font(.title3).symbolRenderingMode(.palette).foregroundStyle(.white, .tint).padding(4) } }
            .contentShape(Rectangle())
            .accessibilityElement()
            .accessibilityLabel((asset.mediaType == .video ? "Video" : "Photo") + (asset.creationDate.map { ", " + $0.formatted(date: .long, time: .shortened) } ?? ""))
            .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
            .onAppear {
                let o = PHImageRequestOptions()
                (o.deliveryMode, o.resizeMode, o.isNetworkAccessAllowed) = (.opportunistic, .fast, false)
                request = Tile.manager.requestImage(for: asset, targetSize: CGSize(width: 260, height: 260), contentMode: .aspectFill, options: o) { i, _ in if let i { image = i } }
            }
            .onDisappear { if let request { Tile.manager.cancelImageRequest(request) } }
    }
    private var length: String { let s = Int(asset.duration.rounded()); return String(format: "%d:%02d", s / 60, s % 60) }
}

/// Deletes here what the computer has, after it has read every file again.
struct Free: View {
    @EnvironmentObject var model: Model
    @State private var found: [(PHAsset, [Ledger.File])] = []
    @State private var looking = true
    @State private var keepFavourites = true
    @State private var older = 30
    @State private var checked = 0
    @State private var busy = false
    @State private var result: String?
    @State private var work: Task<Void, Never>?

    private var which: [(PHAsset, [Ledger.File])] {
        let end = Date().addingTimeInterval(-Double(older) * 86400)
        return found.filter { !(keepFavourites && $0.0.isFavorite) && (older == 0 || ($0.0.creationDate ?? .distantPast) < end) }
    }

    var body: some View {
        Form {
            Section {
                Text("Deletes photos and videos from this \(UIDevice.current.model) that are safe on \(model.computer?.name ?? "the computer"). First the computer reads each one again, completely. Then iOS asks you.")
                Text("They stay in \"Recently Deleted\" for 30 days. With iCloud Photos, they are also deleted on your other devices.").foregroundStyle(.secondary)
            }
            Section {
                Toggle("Keep favourites", isOn: $keepFavourites)
                Picker("Only what is older than", selection: $older) { Text("any age").tag(0); Text("1 week").tag(7); Text("1 month").tag(30); Text("3 months").tag(90); Text("1 year").tag(365) }
            }.disabled(busy)
            Section {
                if looking { HStack { ProgressView(); Text("Looking...") } } else {
                    Fact("Can be deleted", "\(which.count)")
                    Fact("Space", bytes(which.reduce(0) { $0 + $1.1.reduce(0) { $0 + $1.size } }))
                }
                if busy {
                    ProgressView(value: Double(checked), total: Double(max(1, which.count))) { Text("The computer reads them again: \(checked) of \(which.count)") }
                    Button("Stop", role: .destructive) { work?.cancel() }
                } else {
                    Button("Check and delete...", role: .destructive) { work = Task { await go() } }.disabled(looking || which.isEmpty || model.run?.going == true)
                }
                if let result { Text(result) }
            }
        }
        .navigationTitle("Free up space")
        .task { await look() }
        .onDisappear { work?.cancel() }
    }

    private func look() async {
        found = await model.there()
        looking = false
    }

    private func go() async {
        (busy, checked, result) = (true, 0, nil)
        UIApplication.shared.isIdleTimerDisabled = true
        defer { busy = false; UIApplication.shared.isIdleTimerDisabled = false }
        let (good, bad) = await model.sure(which) { checked = $0 }
        if Task.isCancelled { result = "Stopped. Nothing was deleted."; return }
        let more = bad.isEmpty ? "" : "\n\n\(bad.count) stay here. " + Array(Set(bad)).sorted().prefix(3).joined(separator: " ")
        if good.isEmpty { result = "Nothing was deleted." + more; return }
        result = await Library.delete(good) ? "\(good.count) deleted." + more : "Nothing was deleted." + more
        await look()
        model.count()
    }
}

/// The camera, looking for a code. The code can also be pasted as text.
struct Scan: View {
    let found: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var denied = false
    var body: some View {
        NavigationStack {
            VStack(spacing: 14) {
                if AVCaptureDevice.default(for: .video) != nil, !denied {
                    Camera { s in dismiss(); found(s) } denied: { denied = true }.clipShape(RoundedRectangle(cornerRadius: 16)).frame(maxHeight: 460)
                } else {
                    Text(denied ? "Fotarka may not use the camera. You can change this in Settings, or scan the code with the Camera app." : "There is no camera here.").foregroundStyle(.secondary)
                }
                Text("On the computer: Fotarka, Tools, \"Receive from an iPhone or iPad\".").font(.footnote).foregroundStyle(.secondary)
                HStack {
                    TextField("or paste the code as text", text: $text).textFieldStyle(.roundedBorder).textInputAutocapitalization(.never).autocorrectionDisabled()
                    Button("Use") { dismiss(); found(text) }.disabled(text.isEmpty)
                }
            }
            .padding().navigationTitle("Scan the code").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}

struct Camera: UIViewRepresentable {
    let found: (String) -> Void, denied: () -> Void

    final class Eye: UIView, AVCaptureMetadataOutputObjectsDelegate {
        let session = AVCaptureSession()
        var found: ((String) -> Void)?
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        private var turned: NSObjectProtocol?

        func start(_ denied: @escaping () -> Void) {
            AVCaptureDevice.requestAccess(for: .video) { ok in
                DispatchQueue.main.async { [self] in
                    guard ok, let d = AVCaptureDevice.default(for: .video), let i = try? AVCaptureDeviceInput(device: d), session.canAddInput(i) else { return denied() }
                    session.addInput(i)
                    let o = AVCaptureMetadataOutput()
                    session.addOutput(o)
                    o.setMetadataObjectsDelegate(self, queue: .main)
                    if o.availableMetadataObjectTypes.contains(.qr) { o.metadataObjectTypes = [.qr] }
                    let l = layer as! AVCaptureVideoPreviewLayer
                    (l.session, l.videoGravity) = (session, .resizeAspectFill)
                    setNeedsLayout()
                    let s = session
                    DispatchQueue.global(qos: .userInitiated).async { s.startRunning() }
                }
            }
        }
        override func layoutSubviews() {
            super.layoutSubviews()
            guard let c = (layer as? AVCaptureVideoPreviewLayer)?.connection, c.isVideoOrientationSupported, let o = window?.windowScene?.interfaceOrientation else { return }
            c.videoOrientation = AVCaptureVideoOrientation(rawValue: o.rawValue) ?? .portrait
        }
        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput all: [AVMetadataObject], from connection: AVCaptureConnection) {
            guard let s = all.compactMap({ ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }).first(where: { $0.lowercased().hasPrefix("fotarka:") }), let f = found else { return }
            found = nil
            UINotificationFeedbackGenerator().notificationOccurred(.success)
            f(s)
        }
    }

    func makeUIView(context: Context) -> Eye { let e = Eye(); e.found = found; e.start(denied); return e }
    func updateUIView(_ e: Eye, context: Context) {}
    static func dismantleUIView(_ e: Eye, coordinator: ()) { let s = e.session; DispatchQueue.global().async { s.stopRunning() } }
}
