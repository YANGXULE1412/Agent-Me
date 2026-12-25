// Run from the repository root with xcrun swift scripts/build-macos-icon.swift.
// Rebuilds only the macOS bundle icon. The tray and other platforms use separate assets.
import AppKit
import QuartzCore

let icons = URL(fileURLWithPath: "src-tauri/icons", isDirectory: true)
let sourceData = try Data(contentsOf: icons.appendingPathComponent("app-icon-source.png"))
guard let image = NSBitmapImageRep(data: sourceData)?.cgImage, image.width == image.height else {
  fatalError("Expected a square source icon")
}

let files = FileManager.default
let temp = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
let iconset = temp.appendingPathComponent("AgentMe.iconset")
try files.createDirectory(at: iconset, withIntermediateDirectories: true)
defer { try? files.removeItem(at: temp) }

func render(_ pixels: Int) -> Data {
  // Optical insets of the classic macOS icon grid, in physical pixels.
  let insets = [16: 1, 32: 2, 64: 6, 128: 12, 256: 25, 512: 50, 1024: 100]
  let inset = CGFloat(insets[pixels]!) / CGFloat(pixels)
  let side = CGFloat(pixels)
  func bitmap() -> CGContext {
    CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8,
              bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  }
  let source = bitmap()
  source.interpolationQuality = .high
  source.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
  let canvas = CALayer()
  canvas.bounds = CGRect(x: 0, y: 0, width: side, height: side)
  let tile = CALayer()
  tile.frame = canvas.bounds.insetBy(dx: side * inset, dy: side * inset)
  tile.cornerCurve = .continuous
  tile.cornerRadius = tile.bounds.width * 0.225
  tile.masksToBounds = true
  tile.contents = source.makeImage()
  // Keep the mark at its original scale. Only the outer background is clipped.
  tile.contentsRect = CGRect(x: 0, y: 0, width: 1, height: 1).insetBy(dx: inset, dy: inset)
  canvas.addSublayer(tile)
  canvas.shadowColor = NSColor.black.cgColor
  let shadow = max(1, side * 10 / 1024)
  canvas.shadowOffset = CGSize(width: 0, height: pixels == 16 ? 0 : -shadow)
  canvas.shadowOpacity = 0.30
  canvas.shadowRadius = shadow

  let output = bitmap()
  canvas.render(in: output)
  return NSBitmapImageRep(cgImage: output.makeImage()!).representation(using: .png, properties: [:])!
}

for size in [16, 32, 128, 256, 512] {
  for scale in [1, 2] {
    let suffix = scale == 2 ? "@2x" : ""
    let name = "icon_\(size)x\(size)\(suffix).png"
    try render(size * scale).write(to: iconset.appendingPathComponent(name))
  }
}
let output = temp.appendingPathComponent("icon.icns")
let task = Process()
task.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
task.arguments = ["-c", "icns", iconset.path, "-o", output.path]
try task.run()
task.waitUntilExit()
guard task.terminationStatus == 0 else { fatalError("iconutil failed") }
try Data(contentsOf: output).write(to: icons.appendingPathComponent("icon.icns"), options: .atomic)
