import CoreGraphics
import Foundation

let usage = "usage: swift scripts/bench-macos.swift [--size-only] <App.app>..."
var arguments = Array(CommandLine.arguments.dropFirst())
let sizeOnly = arguments.first == "--size-only"
if sizeOnly { arguments.removeFirst() }
guard !arguments.isEmpty else {
  FileHandle.standardError.write((usage + "\n").data(using: .utf8)!)
  exit(2)
}

func bytes(_ url: URL) -> UInt64 {
  guard let walker = FileManager.default.enumerator(
    at: url, includingPropertiesForKeys: [.totalFileAllocatedSizeKey, .isRegularFileKey])
  else { return 0 }
  var total: UInt64 = 0
  for case let file as URL in walker {
    let values = try? file.resourceValues(forKeys: [.totalFileAllocatedSizeKey, .isRegularFileKey])
    if values?.isRegularFile == true { total += UInt64(values?.totalFileAllocatedSize ?? 0) }
  }
  return total
}

func processTable() -> [(pid: Int32, ppid: Int32, rss: UInt64, path: String)] {
  let ps = Process()
  ps.executableURL = URL(fileURLWithPath: "/bin/ps")
  ps.arguments = ["-axo", "pid=,ppid=,rss=,comm="]
  let pipe = Pipe()
  ps.standardOutput = pipe
  try? ps.run()
  let text = String(data: pipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
  ps.waitUntilExit()
  return text.split(separator: "\n").compactMap { line in
    let cols = line.split(separator: " ", maxSplits: 3, omittingEmptySubsequences: true)
    guard cols.count == 4, let pid = Int32(cols[0]), let ppid = Int32(cols[1]), let rss = UInt64(cols[2])
    else { return nil }
    return (pid, ppid, rss * 1024, String(cols[3]))
  }
}

func tree(_ root: Int32) -> [(pid: Int32, rss: UInt64, path: String)] {
  let table = processTable()
  var found: [(Int32, UInt64, String)] = []
  var frontier: Set<Int32> = [root]
  var seen: Set<Int32> = []
  while !frontier.isEmpty {
    seen.formUnion(frontier)
    found += table.filter { frontier.contains($0.pid) }.map { ($0.pid, $0.rss, $0.path) }
    frontier = Set(table.filter { frontier.contains($0.ppid) && !seen.contains($0.pid) }.map(\.pid))
  }
  return found
}

func hasWindow(_ pids: Set<Int32>) -> Bool {
  let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
  return windows.contains { window in
    guard let owner = window[kCGWindowOwnerPID as String] as? Int32,
      (window[kCGWindowLayer as String] as? Int) == 0
    else { return false }
    return pids.contains(owner)
  }
}

func megabytes(_ value: UInt64) -> String { String(format: "%.1f MB", Double(value) / 1_048_576) }

print("| App | Version | On disk | First window | Own memory (10 s idle) | Own processes | Agent children |")
print("| :--- | :--- | ---: | ---: | ---: | ---: | ---: |")
for path in arguments {
  let app = URL(fileURLWithPath: path).absoluteURL.standardizedFileURL
  guard let info = NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist")),
    let executable = info["CFBundleExecutable"] as? String
  else {
    FileHandle.standardError.write("not an app bundle: \(path)\n".data(using: .utf8)!)
    exit(1)
  }
  let name = info["CFBundleName"] as? String ?? app.lastPathComponent
  let version = info["CFBundleShortVersionString"] as? String ?? "?"
  let size = megabytes(bytes(app))
  if sizeOnly {
    print("| \(name) | \(version) | \(size) | | | | |")
    continue
  }
  let home = URL(fileURLWithPath: "/tmp/s1b-\(UUID().uuidString.prefix(8))")
  try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
  let process = Process()
  process.executableURL = app.appendingPathComponent("Contents/MacOS/\(executable)")
  var environment = ProcessInfo.processInfo.environment
  environment["S1_HOME"] = home.path
  environment.removeValue(forKey: "S1_SOCKET")
  process.environment = environment
  process.standardOutput = FileHandle.nullDevice
  process.standardError = FileHandle.nullDevice
  let start = Date()
  try process.run()
  var launch = "timeout"
  while Date().timeIntervalSince(start) < 30 {
    if hasWindow(Set(tree(process.processIdentifier).map(\.pid))) {
      launch = String(format: "%.0f ms", Date().timeIntervalSince(start) * 1000)
      break
    }
    usleep(5_000)
  }
  Thread.sleep(forTimeInterval: 10)
  let members = tree(process.processIdentifier)
  let own = members.filter { $0.path.hasPrefix(app.path + "/") }
  let children = members.filter { !$0.path.hasPrefix(app.path + "/") }
  let memory = megabytes(own.reduce(0) { $0 + $1.rss })
  let agents = megabytes(children.reduce(0) { $0 + $1.rss })
  print("| \(name) | \(version) | \(size) | \(launch) | \(memory) | \(own.count) | \(children.count) · \(agents) |")
  for member in members.reversed() { kill(member.pid, SIGTERM) }
  process.waitUntilExit()
  try? FileManager.default.removeItem(at: home)
}
