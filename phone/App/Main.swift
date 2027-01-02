// The screens: one list on an iPhone, two columns on an iPad.
import Photos
import SwiftUI
import UniformTypeIdentifiers

@main
struct FotarkaApp: App {
    @StateObject private var model = Model()
    @Environment(\.scenePhase) private var phase
    var body: some Scene {
        WindowGroup {
            Root().environmentObject(model)
                .onOpenURL { model.offer($0.absoluteString) }
                .onChange(of: phase) { p in if p == .active, model.run?.going != true { model.count() } }
                #if TRY
                .task { await Try.go(model) }
                #endif
        }
    }
}

func bytes(_ n: Int64) -> String { ByteCountFormatter.string(fromByteCount: n, countStyle: .file) }
func rate(_ v: Double) -> String { v >= 10e6 ? String(format: "%.0f MB/s", v / 1e6) : String(format: "%.1f MB/s", v / 1e6) }
func time(_ t: TimeInterval) -> String {
    let f = DateComponentsFormatter()
    (f.unitsStyle, f.allowedUnits, f.maximumUnitCount) = (.short, t < 60 ? [.second] : [.hour, .minute], 2)
    return f.string(from: max(1, t)) ?? ""
}

struct Root: View {
    @EnvironmentObject var model: Model
    @State private var columns = NavigationSplitViewVisibility.all

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) { Home() } detail: {
            NavigationStack {
                switch model.page {
                case .new, .choose: Choose(new: model.page == .new).id(model.page)
                case .sending: if let r = model.run { Sending(run: r) } else { Empty() }
                case .folder: Folders(model).id(model.computer?.id)
                case .free: Free()
                case .options: Options()
                case nil: Empty()
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
        .alert(model.trouble?.title ?? "", isPresented: Binding(get: { model.trouble != nil }, set: { if !$0 { model.trouble = nil } }), presenting: model.trouble) { _ in Button("OK") {} } message: { Text($0.text) }
        .alert("Pair with \(model.offered?.name ?? "")?", isPresented: Binding(get: { model.offered != nil }, set: { if !$0 { model.offered = nil } }), presenting: model.offered) { c in
            Button("Pair") { Task { await model.pair(c) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in Text("Only do this with a code that you see on your own computer now. What you choose to send goes there.") }
    }
}

struct Empty: View {
    @EnvironmentObject var model: Model
    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "arrow.up.to.line.compact").font(.system(size: 46)).foregroundStyle(.tint)
            Text(model.computer == nil ? "Pair this \(UIDevice.current.model) with your computer first." : "Choose what to send.").font(.title3)
            Text("Everything arrives exactly as it is here, and nothing is ever deleted without asking you.").foregroundStyle(.secondary)
        }
        .multilineTextAlignment(.center).padding(40)
    }
}

struct Home: View {
    @EnvironmentObject var model: Model
    @State private var files = false

    var body: some View {
        List(selection: $model.page) {
            Section {
                if let c = model.computer {
                    HStack(spacing: 12) {
                        Image(systemName: "desktopcomputer").font(.title2).foregroundStyle(.tint)
                        VStack(alignment: .leading) {
                            Text(c.name).font(.headline)
                            if let d = c.last { Text("Last connected \(d.formatted(date: .abbreviated, time: .shortened))").font(.footnote).foregroundStyle(.secondary) }
                        }
                        Spacer()
                        if model.kept.computers.count > 1 {
                            Menu { ForEach(model.kept.computers) { k in Button(k.name) { model.kept.active = k.id; model.count() } } } label: { Image(systemName: "chevron.up.chevron.down") }
                                .accessibilityLabel("Choose another computer")
                        }
                    }
                } else {
                    Text("On your computer, open Fotarka, then Tools, then \"Receive from an iPhone or iPad\". Scan the code that it shows.").font(.callout)
                }
                Button { model.scanning = true } label: { Label(model.computer == nil ? "Scan the code" : "Pair another computer", systemImage: "qrcode.viewfinder") }.disabled(model.pairing)
                if model.pairing { HStack { ProgressView(); Text("Connecting...").foregroundStyle(.secondary) } }
            } header: { Text("Computer") }

            if model.computer != nil {
                if let r = model.run { Section { NavigationLink(value: Model.Page.sending) { Status(run: r) } } }
                Section {
                    NavigationLink(value: Model.Page.folder) {
                        HStack { Label("Save in", systemImage: "tray.and.arrow.down"); Spacer(); Text(model.goal.title).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head) }
                    }
                } footer: { if model.goal.path == nil { Text("The computer makes folders for this \(UIDevice.current.model) and for the date.") } }
                Section {
                    NavigationLink(value: Model.Page.new) {
                        HStack { Label("New photos and videos", systemImage: "sparkles"); Spacer(); if let n = model.fresh { Text("\(n)").foregroundStyle(.secondary).monospacedDigit() } }
                    }
                    NavigationLink(value: Model.Page.choose) { Label("Choose photos and videos", systemImage: "photo.on.rectangle.angled") }
                    Button { files = true } label: { Label("Choose files or a folder", systemImage: "folder") }.disabled(model.run?.going == true)
                } header: { Text("Send") }
                Section {
                    Picker("How to send", selection: $model.kept.choices.way) { ForEach(Way.allCases) { Text($0.title).tag($0) } }
                    NavigationLink(value: Model.Page.options) { Label("Options", systemImage: "slider.horizontal.3") }
                } footer: { Text(model.kept.choices.way.words) }
                Section { NavigationLink(value: Model.Page.free) { Label("Free up space here", systemImage: "internaldrive") } }
            }
        }
        .navigationTitle("Fotarka")
        .sheet(isPresented: $model.scanning, onDismiss: { // only now: iOS shows no question while the camera is still closing
            if let s = model.scanned { model.scanned = nil; model.offer(s) }
        }) { Scan { model.scanned = $0 } }
        .fileImporter(isPresented: $files, allowedContentTypes: [.item, .folder], allowsMultipleSelection: true) { r in
            switch r {
            case .success(let u): if !u.isEmpty { model.send(files: u) }
            case .failure(let e): model.trouble = .init(title: "These files can't be opened", text: e.localizedDescription)
            }
        }
        .task { model.count() }
    }
}

struct Status: View {
    @ObservedObject var run: Run
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(run.going ? run.line ?? "Sending to \(run.computer.name)" : run.error == nil ? "Last transfer" : "It could not finish").font(.headline)
            if run.going { ProgressView(value: run.part) }
            Text("\(run.done) of \(run.total) files").font(.footnote).foregroundStyle(.secondary).monospacedDigit()
        }
    }
}

struct Sending: View {
    @EnvironmentObject var model: Model
    @ObservedObject var run: Run

    var body: some View {
        List {
            Section {
                VStack(alignment: .leading, spacing: 10) {
                    HStack(alignment: .firstTextBaseline) {
                        Text("\(Int(run.part * 100))%").font(.system(size: 44, weight: .semibold, design: .rounded)).monospacedDigit()
                        Spacer()
                        if run.going, run.speed > 0 { Text(rate(run.speed)).font(.title3).monospacedDigit().foregroundStyle(.secondary) }
                    }
                    ProgressView(value: run.part)
                    Text(words).font(.subheadline).foregroundStyle(.secondary).monospacedDigit()
                    if let l = run.line { HStack { ProgressView(); Text(l) }.font(.subheadline) }
                    if let e = run.error { Label(e, systemImage: "exclamationmark.triangle.fill").foregroundStyle(.orange) }
                    if !run.text.isEmpty { Text(run.text).font(.subheadline) }
                }.padding(.vertical, 4)
                if run.going {
                    Button("Stop", role: .destructive) { run.stop() }
                    Text("Keep this app open. You can lock the screen or use another app for a moment: it then goes on by itself, or continues when you come back.").font(.footnote).foregroundStyle(.secondary)
                } else if !run.wrong.isEmpty || run.done < run.total {
                    Button("Try the rest again") { model.again() }
                }
            }
            Section {
                if run.goal.path != nil { Fact("Saved in", run.goal.title) }
                Fact("Original size of what is done", bytes(run.finished))
                Fact("Sent over the network", bytes(run.sent))
                if run.saved > 0 { Fact("Data saved by packing here", bytes(run.saved)) }
                if run.had > 0 { Fact("The computer had them already", "\(run.had)") }
                if run.cloud > 0 { Fact("Only in iCloud, not sent", "\(run.cloud)") }
            } footer: { if run.cloud > 0 { Text("Options has a switch to fetch these from iCloud. That uses your internet connection.") } }
            if !run.wrong.isEmpty {
                Section("Not sent") {
                    ForEach(run.wrong) { r in VStack(alignment: .leading) { Text(r.name); if case .failed(let s) = r.state { Text(s).font(.footnote).foregroundStyle(.secondary) } } }
                }
            }
            if !run.rows.isEmpty {
                Section("Files") { ForEach(run.rows) { r in HStack { Text(r.name).lineLimit(1).truncationMode(.middle); Spacer(); Mark(state: r.state) } } }
            }
        }
        .navigationTitle(run.going ? "Sending" : run.error == nil && run.done == run.total && run.wrong.isEmpty ? "All safe" : "Finished")
        .navigationBarTitleDisplayMode(.inline)
    }

    private var words: String {
        var s = "\(run.done) of \(run.total) files"
        if run.size > 0 { s += ", \(bytes(run.size)) in all" }
        if run.going, let l = run.left, l > 1, l < 1e6 { s += ", about \(time(l)) left" }
        return s
    }
}

struct Fact: View {
    let name: String, value: String
    init(_ n: String, _ v: String) { (name, value) = (n, v) }
    var body: some View { HStack { Text(name); Spacer(); Text(value).foregroundStyle(.secondary).monospacedDigit() } }
}

struct Mark: View {
    let state: Stage
    var body: some View {
        switch state {
        case .waiting: Text("waiting").foregroundStyle(.secondary)
        case .reading: busy("reading")
        case .packing: busy("packing")
        case .sending: busy("sending")
        case .checking: busy("being checked")
        case .done: Label("safe", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
        case .have: Label("there already", systemImage: "checkmark.circle").foregroundStyle(.green)
        case .cloud: Label("in iCloud", systemImage: "icloud").foregroundStyle(.secondary)
        case .failed: Label("not sent", systemImage: "exclamationmark.triangle.fill").foregroundStyle(.orange)
        }
    }
    private func busy(_ s: String) -> some View { HStack(spacing: 6) { ProgressView().controlSize(.small); Text(s).foregroundStyle(.secondary) } }
}

struct Options: View {
    @EnvironmentObject var model: Model
    @State private var leaving: Computer?
    var body: some View {
        Form {
            Section {
                Picker("How to send", selection: $model.kept.choices.way) { ForEach(Way.allCases) { Text($0.title).tag($0) } }
            } footer: { Text(Way.allCases.map { "\($0.title): \($0.words)" }.joined(separator: "\n\n")) }
            Section {
                Toggle("Let the computer do the checking", isOn: $model.kept.choices.computerChecks)
            } footer: { Text("Saves time and battery here. Off: every file that is packed here is also restored and compared here before it is sent. The computer checks every file in any case, and only then it counts as safe.") }
            Section {
                Toggle("Skip what the computer already has", isOn: $model.kept.choices.skipKnown)
            } footer: { Text("It looks at the contents, not only at the name.") }
            Section {
                Toggle("Also send edited versions", isOn: $model.kept.choices.edits)
                Toggle("Fetch originals from iCloud", isOn: $model.kept.choices.cloud)
            } footer: { Text("The original always goes too. With \"Optimise Storage\", some originals are only in iCloud: fetching them uses your internet connection.") }
            Section {
                TextField("Name", text: $model.kept.name)
            } header: { Text("Name of this device") } footer: { Text("The computer makes a folder with this name. It counts from the next pairing on.") }
            Section("Paired computers") {
                ForEach(model.kept.computers) { c in
                    HStack { Text(c.name); Spacer(); Button("Forget", role: .destructive) { leaving = c }.buttonStyle(.borderless) }
                }
            }
            Section { Fact("Version", "\(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "") (experiment)") }
        }
        .navigationTitle("Options")
        .confirmationDialog("Forget \(leaving?.name ?? "")?", isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }), titleVisibility: .visible, presenting: leaving) { c in
            Button("Forget", role: .destructive) { model.forget(c) }
        } message: { _ in Text("You can pair it again with a new code. What was sent stays there.") }
    }
}
