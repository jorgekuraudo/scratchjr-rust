// Live macOS camera preview/snapshot helper for ScratchJr's paint editor.
//
// Usage: camera_capture --preview
//
// Protocol (stdout, after the camera permission prompt is handled):
//   INFO <camera_count> <current_index>\n
//   FRAME <byte_len>\n<JPEG bytes>          repeated live preview frames
//   SNAP ok\n | SNAP err <message>\n        response to a snapshot request
//   ERR <message>\n                         fatal startup/capture error
// Stdin commands (one per line):
//   snap <output.jpg> | flip | quit
//
// This mirrors the original ScratchJr camera flow: the app shows a live,
// mirrored feed inside the chosen shape/region and takes a still photo from
// the same feed when the shutter is pressed.
import AVFoundation
import CoreImage
import CoreMedia
import CoreVideo
import Foundation

let stdoutLock = NSLock()
let stateLock = NSLock()
let sessionQueue = DispatchQueue(label: "scratchjr.camera.session")
let frameQueue = DispatchQueue(label: "scratchjr.camera.frames")
let previewContext = CIContext(options: [.cacheIntermediates: false])
let snapshotContext = CIContext(options: [.cacheIntermediates: false])

func writeStdout(_ data: Data) {
    stdoutLock.lock()
    FileHandle.standardOutput.write(data)
    stdoutLock.unlock()
}

func sendLine(_ line: String) {
    writeStdout(Data((line + "\n").utf8))
}

func sendFrame(_ jpeg: Data) {
    var packet = Data("FRAME \(jpeg.count)\n".utf8)
    packet.append(jpeg)
    writeStdout(packet)
}

func fail(_ message: String, _ code: Int32) -> Never {
    sendLine("ERR \(message)")
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(code)
}

func jpegData(_ image: CGImage, quality: CGFloat) -> Data? {
    guard let cfData = CFDataCreateMutable(kCFAllocatorDefault, 0) else { return nil }
    guard let dest = CGImageDestinationCreateWithData(cfData, "public.jpeg" as CFString, 1, nil)
    else { return nil }
    let opts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: quality]
    CGImageDestinationAddImage(dest, image, opts as CFDictionary)
    guard CGImageDestinationFinalize(dest) else { return nil }
    return cfData as Data
}

func makeCGImage(from buffer: CVPixelBuffer, context: CIContext, mirror: Bool, maxDimension: CGFloat?) -> CGImage? {
    var ci = CIImage(cvPixelBuffer: buffer)
    let w = ci.extent.width
    let h = ci.extent.height
    let scale = maxDimension.map { min(1.0, $0 / max(w, h)) } ?? 1.0
    if mirror {
        // Flip horizontally around the frame, then scale to the preview size.
        ci = ci.transformed(by: CGAffineTransform(scaleX: -scale, y: scale))
            .transformed(by: CGAffineTransform(translationX: w * scale, y: 0))
    } else if scale != 1.0 {
        ci = ci.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
    }
    return context.createCGImage(ci, from: ci.extent)
}

final class FrameDelegate: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    var lastPreview = 0.0
    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard let pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        stateLock.lock()
        latestBuffer = pixelBuffer
        stateLock.unlock()
        let now = CFAbsoluteTimeGetCurrent()
        if now - lastPreview < (1.0 / 15.0) { return }
        lastPreview = now
        guard let cg = makeCGImage(from: pixelBuffer, context: previewContext, mirror: true, maxDimension: 640),
              let data = jpegData(cg, quality: 0.58) else { return }
        sendFrame(data)
    }
}

let frameDelegate = FrameDelegate()
var latestBuffer: CVPixelBuffer?
var devices: [AVCaptureDevice] = []
var currentIndex = 0
let session = AVCaptureSession()
let output = AVCaptureVideoDataOutput()

if CommandLine.arguments.contains("--selftest") {
    var pb: CVPixelBuffer?
    let attrs = [kCVPixelBufferCGImageCompatibilityKey: true, kCVPixelBufferCGBitmapContextCompatibilityKey: true] as CFDictionary
    let st = CVPixelBufferCreate(kCFAllocatorDefault, 64, 48, kCVPixelFormatType_32BGRA, attrs, &pb)
    guard st == kCVReturnSuccess, let buffer = pb,
          let cg = makeCGImage(from: buffer, context: previewContext, mirror: true, maxDimension: 32),
          let jpg = jpegData(cg, quality: 0.6) else {
        fail("selftest conversion failed", 5)
    }
    sendLine("SELFTEST ok \(jpg.count)")
    exit(0)
}
guard CommandLine.arguments.contains("--preview") else {
    fail("usage: camera_capture --preview", 64)
}

let status = AVCaptureDevice.authorizationStatus(for: .video)
if status == .denied || status == .restricted {
    fail("camera permission denied", 3)
}
if status == .notDetermined {
    let sem = DispatchSemaphore(value: 0)
    AVCaptureDevice.requestAccess(for: .video) { _ in sem.signal() }
    _ = sem.wait(timeout: .now() + 30)
}
guard AVCaptureDevice.authorizationStatus(for: .video) == .authorized else {
    fail("camera permission not granted", 3)
}

devices = AVCaptureDevice.devices(for: .video)
guard !devices.isEmpty else { fail("no camera device available", 4) }

func configureInput(index: Int) -> Bool {
    guard index >= 0 && index < devices.count else { return false }
    session.beginConfiguration()
    for input in session.inputs { session.removeInput(input) }
    do {
        let input = try AVCaptureDeviceInput(device: devices[index])
        guard session.canAddInput(input) else {
            session.commitConfiguration()
            return false
        }
        session.addInput(input)
    } catch {
        session.commitConfiguration()
        return false
    }
    session.commitConfiguration()
    return true
}

session.sessionPreset = .high
output.alwaysDiscardsLateVideoFrames = true
output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA)]
output.setSampleBufferDelegate(frameDelegate, queue: frameQueue)
guard session.canAddOutput(output) else { fail("cannot add camera output", 4) }
session.addOutput(output)
guard configureInput(index: 0) else { fail("cannot open camera device", 4) }

sendLine("INFO \(devices.count) 0")
sessionQueue.async {
    session.startRunning()
    sendLine("READY")
}

func snapshot(to path: String) {
    stateLock.lock()
    let buffer = latestBuffer
    stateLock.unlock()
    guard let buffer = buffer else {
        sendLine("SNAP err camera feed not ready")
        return
    }
    guard let cg = makeCGImage(from: buffer, context: snapshotContext, mirror: true, maxDimension: nil),
          let data = jpegData(cg, quality: 0.92) else {
        sendLine("SNAP err cannot encode photo")
        return
    }
    do {
        try data.write(to: URL(fileURLWithPath: path))
        sendLine("SNAP ok")
    } catch {
        sendLine("SNAP err cannot write photo: \(error.localizedDescription)")
    }
}

func switchCamera() {
    sessionQueue.async {
        stateLock.lock()
        let count = devices.count
        let index = currentIndex
        stateLock.unlock()
        if count <= 1 {
            sendLine("INFO \(count) \(index)")
            return
        }
        let next = (index + 1) % count
        if configureInput(index: next) {
            stateLock.lock()
            currentIndex = next
            stateLock.unlock()
            sendLine("INFO \(count) \(next)")
        } else {
            _ = configureInput(index: index)
            sendLine("ERR cannot switch camera")
        }
    }
}

while let line = readLine() {
    let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { continue }
    if trimmed == "quit" { break }
    if trimmed == "flip" {
        switchCamera()
        continue
    }
    if trimmed.hasPrefix("snap ") {
        let path = String(trimmed.dropFirst(5))
        if path.isEmpty {
            sendLine("SNAP err missing output path")
        } else {
            snapshot(to: path)
        }
        continue
    }
}
sessionQueue.sync { session.stopRunning() }
