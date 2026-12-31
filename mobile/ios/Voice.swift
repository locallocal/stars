import AVFoundation
import Speech

@MainActor final class Voice {
  private var audio: AVAudioEngine?
  private var speechTask: SFSpeechRecognitionTask?
  private var stream: SFSpeechAudioBufferRecognitionRequest?
  private var done: ((String?, String?) -> Void)?
  private var timer: Timer?
  private var transcript = ""

  func start(_ completion: @escaping (String?, String?) -> Void) {
    stop()
    done = completion
    SFSpeechRecognizer.requestAuthorization { [weak self] status in
      Task { @MainActor in
        guard status == .authorized else {
          self?.stop()
          return
        }
        AVAudioSession.sharedInstance().requestRecordPermission { granted in
          Task { @MainActor in
            if granted { self?.record() } else { self?.stop() }
          }
        }
      }
    }
  }
  private func record() {
    guard done != nil, let recognizer = SFSpeechRecognizer(locale: Locale(identifier: Device.shared.speechLanguage)),
      recognizer.isAvailable
    else {
      stop()
      return
    }
    do {
      let session = AVAudioSession.sharedInstance()
      try session.setCategory(.record, mode: .measurement)
      try session.setActive(true)
      let engine = AVAudioEngine()
      let request = SFSpeechAudioBufferRecognitionRequest()
      stream = request
      request.shouldReportPartialResults = true
      if recognizer.supportsOnDeviceRecognition { request.requiresOnDeviceRecognition = true }
      let input = engine.inputNode
      let format = input.outputFormat(forBus: 0)
      guard format.sampleRate > 0, format.channelCount > 0 else {
        stop()
        return
      }
      input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
        request.append(buffer)
      }
      audio = engine
      engine.prepare()
      try engine.start()
      speechTask = recognizer.recognitionTask(with: request) {
        [weak self, weak request] result, error in
        Task { @MainActor in
          guard let self, let request, self.stream === request else { return }
          if let result { self.transcript = result.bestTranscription.formattedString }
          if error != nil || result?.isFinal == true { self.stop() } else { self.limit(2) }
        }
      }
      limit(18)
    } catch { stop() }
  }
  private func limit(_ seconds: TimeInterval) {
    timer?.invalidate()
    timer = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak self] _ in
      Task { @MainActor in self?.stop() }
    }
  }
  func stop() {
    timer?.invalidate()
    if let engine = audio {
      engine.stop()
      engine.inputNode.removeTap(onBus: 0)
      audio = nil
    }
    stream?.endAudio()
    stream = nil
    speechTask?.cancel()
    speechTask = nil
    if done != nil {
      try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
    let callback = done
    done = nil
    callback?(transcript, transcript.isEmpty ? deviceText("未识别到语音，请检查听写与麦克风权限") : nil)
    transcript = ""
  }
}
