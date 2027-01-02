// Where files go on the computer: as it sorts them itself, or into a folder that is chosen or made here.
import SwiftUI

/// The folders on the computer, as far as they have been opened here.
@MainActor
final class Shelf: ObservableObject {
    @Published private(set) var at: [String] = []
    @Published private(set) var list: Browser.Listing?
    @Published private(set) var wrong: String?
    @Published private(set) var line: String?
    private let model: Model
    private let browser: Browser?

    init(_ m: Model) {
        model = m
        at = m.goal.path ?? []
        let said = Said()
        browser = m.computer.map { c in
            Browser(c, device: m.kept.device, name: m.kept.name) { n in Task { @MainActor in said.shelf?.hear(n) } }
        }
        said.shelf = self
    }
    @MainActor private final class Said { weak var shelf: Shelf?; nonisolated init() {} }

    private func hear(_ n: News) {
        switch n {
        case .line(let s): line = s
        case .name(let c): model.know(c)
        default: break
        }
    }

    func load() async {
        guard let browser else { return }
        (list, wrong) = (nil, nil)
        let here = at
        do {
            let l = try await browser.list(here)
            if here == at { list = l }
        } catch is CancellationError {} catch { if here == at, !Task.isCancelled { wrong = error.localizedDescription } }
    }

    func open(_ path: [String]) async { at = path; await load() }
    func back(to n: Int) async { await open(Array(at.prefix(n))) }

    /// A new folder in the one that is open. Whoever makes it wants to use it.
    func make(_ name: String) async {
        guard let browser else { return }
        do {
            at.append(try await browser.make(name, in: at))
            choose(at)
            await load()
        } catch is CancellationError {} catch { model.trouble = .init(title: "There is no new folder", text: error.localizedDescription) }
    }

    func choose(_ path: [String]?) { model.goal.choose(path) }
    func close() { if let browser { Task { await browser.close() } } }
}

struct Folders: View {
    @EnvironmentObject var model: Model
    @StateObject private var shelf: Shelf
    @State private var naming = false
    @State private var name = ""
    @State private var work: Task<Void, Never>?

    init(_ m: Model) { _shelf = StateObject(wrappedValue: Shelf(m)) }

    private var busy: Bool { model.run?.going == true }
    private var root: String { shelf.list?.root ?? "Main folder" }

    var body: some View {
        List {
            Section {
                Pick(title: "Automatic", image: "wand.and.stars", on: model.goal.path == nil) { shelf.choose(nil) }
            } footer: { Text("The computer makes a folder for this \(UIDevice.current.model), and folders for the months or days if that is chosen there.") }
            if !model.goal.recent.isEmpty {
                Section("Used before") {
                    ForEach(model.goal.recent, id: \.self) { p in
                        Pick(title: Goal.title(p), image: "clock", on: model.goal.path == p) { shelf.choose(p) }
                            .swipeActions { Button("Remove") { model.goal.recent.removeAll { $0 == p } } }
                    }
                }
            }
            Section {
                if busy { Text("The folders can be opened again when this transfer is done.").foregroundStyle(.secondary) } else { folders }
            } header: { Text(([root] + shelf.at).joined(separator: " / ")).textCase(nil) } footer: {
                if shelf.list?.more == true { Text("There are more folders than can be shown here.") }
            }
            Section {
                Toggle("Also put files there that the computer has in another folder", isOn: $model.goal.fill)
            } footer: { Text("They aren't sent again: the computer makes a copy. Off: they stay only where they are. This needs the switch \"Skip what the computer already has\" in Options.") }
        }
        .disabled(busy)
        .navigationTitle("Save in")
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .bottom) {
            if shelf.list != nil, !busy {
                Group {
                    if model.goal.path == shelf.at {
                        Label("Files are saved in \(shelf.at.last ?? root)", systemImage: "checkmark.circle.fill").foregroundStyle(.green).lineLimit(2)
                    } else {
                        Button { shelf.choose(shelf.at) } label: { Text("Save in \(shelf.at.last ?? root)").lineLimit(1).frame(maxWidth: .infinity) }.buttonStyle(.borderedProminent)
                    }
                }.frame(maxWidth: .infinity).padding(12).background(.bar)
            }
        }
        .alert("New folder in \(shelf.at.last ?? root)", isPresented: $naming) {
            TextField("Name", text: $name)
            Button("Make") { let n = name; go { await shelf.make(n) } }
            Button("Cancel", role: .cancel) {}
        }
        .task(id: busy) { if !busy { await shelf.load() } }
        .onDisappear { work?.cancel(); shelf.close() }
    }

    @ViewBuilder private var folders: some View {
        if !shelf.at.isEmpty {
            Button { go { await shelf.back(to: shelf.at.count - 1) } } label: { Label("Back to \(shelf.at.dropLast().last ?? root)", systemImage: "chevron.left") }
        }
        if let l = shelf.list {
            ForEach(l.names, id: \.self) { n in
                Button { go { await shelf.open(shelf.at + [n]) } } label: {
                    HStack { Label(n, systemImage: "folder").lineLimit(1); Spacer(); Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(.tertiary) }
                }.foregroundStyle(.primary)
            }
            if l.names.isEmpty { Text("There are no folders in here.").foregroundStyle(.secondary) }
            Button { name = ""; naming = true } label: { Label("New folder...", systemImage: "folder.badge.plus") }
        } else if let w = shelf.wrong {
            Text(w).foregroundStyle(.secondary)
            Button("Try again") { go { await shelf.load() } }
        } else {
            HStack(spacing: 10) { ProgressView(); Text(shelf.line ?? "Looking...").foregroundStyle(.secondary) }
        }
    }

    /// One thing after the other: what was asked before doesn't count any more.
    private func go(_ what: @escaping @MainActor () async -> Void) {
        work?.cancel()
        work = Task { await what() }
    }
}

struct Pick: View {
    let title: String, image: String, on: Bool, action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack { Label(title, systemImage: image).lineLimit(2); Spacer(); if on { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint) } }
        }
        .foregroundStyle(.primary)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}
