import FluidAudio
import Foundation

enum CohereNano {
  static let repo = "FluidInference/cohere-transcribe-2.0-nano-coreml"
  private static let revision = "e662d2c9cf781c4a6303f023d99999e8acfcbe87"
  // The pinned q8 export includes uncompiled duplicates. Only fetch runtime assets.
  private static let files: [(String, Int)] = [
    ("cohere_encoder.mlmodelc/analytics/coremldata.bin", 243),
    ("cohere_encoder.mlmodelc/coremldata.bin", 540),
    ("cohere_encoder.mlmodelc/metadata.json", 2869),
    ("cohere_encoder.mlmodelc/model.mil", 1_301_280),
    ("cohere_encoder.mlmodelc/weights/weight.bin", 359_977_728),
    ("cohere_decoder_cache_external_v3.mlmodelc/analytics/coremldata.bin", 243),
    ("cohere_decoder_cache_external_v3.mlmodelc/coremldata.bin", 1127),
    ("cohere_decoder_cache_external_v3.mlmodelc/metadata.json", 8727),
    ("cohere_decoder_cache_external_v3.mlmodelc/model.mil", 198499),
    ("cohere_decoder_cache_external_v3.mlmodelc/weights/weight.bin", 167_981_120),
    ("vocab.json", 322131),
  ]

  private static func valid(_ url: URL, size: Int) -> Bool {
    let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey])
    return values?.isRegularFile == true && values?.fileSize == size
  }

  static func ready(in directory: URL) -> Bool {
    files.allSatisfy { path, size in valid(directory.appendingPathComponent(path), size: size) }
  }

  static func load(in directory: URL, progress: ((Double, String) -> Void)?) async throws
    -> CoherePipeline.LoadedModels
  {
    let total = files.reduce(0) { $0 + $1.1 }
    var received = 0
    for (path, size) in files {
      try Task.checkCancellation()
      let destination = directory.appendingPathComponent(path)
      if !valid(destination, size: size) {
        let remote = URL(string: "https://huggingface.co/\(repo)/resolve/\(revision)/q8/\(path)")!
        let offset = received
        let delegate = DownloadProgress { bytes in
          progress?(Double(offset + Int(bytes)) / Double(total), path)
        }
        let (file, response) = try await URLSession.shared.download(
          from: remote, delegate: delegate)
        defer { try? FileManager.default.removeItem(at: file) }
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
          valid(file, size: size)
        else { throw URLError(.badServerResponse, userInfo: [NSURLErrorKey: remote]) }
        try FileManager.default.createDirectory(
          at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
        if FileManager.default.fileExists(atPath: destination.path) {
          _ = try FileManager.default.replaceItemAt(destination, withItemAt: file)
        } else {
          try FileManager.default.moveItem(at: file, to: destination)
        }
      }
      received += size
      progress?(Double(received) / Double(total), path)
    }
    return try await CoherePipeline.loadModels(
      encoderDir: directory, decoderDir: directory, vocabDir: directory, model: .transcribe2Nano)
  }

  private final class DownloadProgress: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    let update: (Int64) -> Void
    init(_ update: @escaping (Int64) -> Void) { self.update = update }
    func urlSession(
      _ session: URLSession, downloadTask: URLSessionDownloadTask,
      didFinishDownloadingTo location: URL
    ) {}
    func urlSession(
      _ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
      totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64
    ) {
      update(totalBytesWritten)
    }
  }
}
