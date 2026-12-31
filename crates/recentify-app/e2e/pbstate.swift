// 클립보드 상태를 내용 없이 요약한다: 변경 횟수와 모든 항목·형식·데이터의 SHA-256.
import AppKit
import CryptoKit
let pb = NSPasteboard.general
var h = SHA256()
for item in pb.pasteboardItems ?? [] {
    for t in item.types.sorted(by: { $0.rawValue < $1.rawValue }) {
        h.update(data: Data(t.rawValue.utf8))
        if let d = item.data(forType: t) { h.update(data: d) }
    }
    h.update(data: Data([0]))
}
let mode = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "hash"
if mode == "string" { print(pb.string(forType: .string) ?? "") }   // ⌘C 검증용. 테스트가 직접 넣은 값만 읽는다.
else if mode == "files" {   // 파일 주소가 몇 개 올라와 있는지. 내용은 출력하지 않는다.
    print((pb.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) ?? []).count)
}
else { print("count=\(pb.changeCount) sha=\(h.finalize().map { String(format: "%02x", $0) }.joined().prefix(16))") }
