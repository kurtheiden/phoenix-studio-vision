import Foundation
import Phoenix

private struct APIInfoResult: Decodable {
    let contractVersion: UInt32

    enum CodingKeys: String, CodingKey {
        case contractVersion = "contract_version"
    }
}

private struct APIInfoEnvelope: Decodable {
    let ok: Bool
    let result: APIInfoResult?
    let error: ResponseError?
}

private struct ResponseError: Decodable {
    let kind: String
    let code: String?
    let message: String?
    let appError: AppErrorPayload?

    enum CodingKeys: String, CodingKey {
        case kind
        case code
        case message
        case appError = "app_error"
    }
}

private struct AppErrorPayload: Decodable {
    let category: String
    let displayMessage: String
    let technicalMessage: String
    let diagnosticCode: String

    enum CodingKeys: String, CodingKey {
        case category
        case displayMessage = "display_message"
        case technicalMessage = "technical_message"
        case diagnosticCode = "diagnostic_code"
    }
}

private struct InspectEnvelope: Decodable {
    let ok: Bool
    let result: ProjectInspection?
    let error: ResponseError?
}

private struct DiagnosticsEnvelope: Decodable {
    let ok: Bool
    let result: DiagnosticsSummary?
    let error: ResponseError?
}

private struct ExportEnvelope: Decodable {
    let ok: Bool
    let result: ExportSequenceResult?
    let error: ResponseError?
}

private struct DiagnosticsRequest: Encodable {
    let operation = "get_diagnostics"
    let payload: Payload

    struct Payload: Encodable {
        let sessionID: String
        let diagnosticsLevel: String
        var includeFieldTrace: Bool? = nil

        enum CodingKeys: String, CodingKey {
            case sessionID = "session_id"
            case diagnosticsLevel = "diagnostics_level"
            case includeFieldTrace = "include_field_trace"
        }
    }
}

private struct InspectRequest: Encodable {
    let operation = "inspect_project"
    let contractVersion: UInt32
    let payload: Payload

    struct Payload: Encodable {
        let sourcePath: String
        let diagnosticsLevel = "summary"

        enum CodingKeys: String, CodingKey {
            case sourcePath = "source_path"
            case diagnosticsLevel = "diagnostics_level"
        }
    }

    enum CodingKeys: String, CodingKey {
        case operation
        case contractVersion = "contract_version"
        case payload
    }
}

private enum PhoenixCoreError: LocalizedError {
    case abiMismatch(UInt32)
    case status(Int32)
    case invalidResponse
    case transport(String)
    case application(String)

    var errorDescription: String? {
        switch self {
        case .abiMismatch(let version): return "Unsupported Phoenix ABI version \(version)."
        case .status(let status): return "Phoenix call failed (status \(status))."
        case .invalidResponse: return "Phoenix returned an invalid handshake response."
        case .transport(let message): return "Phoenix transport error: \(message)"
        case .application(let message): return "Phoenix Core error: \(message)"
        }
    }
}

actor PhoenixCore: PhoenixCoreServing {
    private var handle: phoenix_service_handle_t = 0
    private var destroyed = false

    deinit {
        if handle != 0 {
            _ = phoenix_service_destroy(handle)
        }
    }

    func handshake() throws -> UInt32 {
        guard phoenix_abi_version() == 1 else {
            throw PhoenixCoreError.abiMismatch(phoenix_abi_version())
        }

        if handle == 0 {
            var created: phoenix_service_handle_t = 0
            let status = phoenix_service_create(&created)
            guard status == 0, created != 0 else {
                throw PhoenixCoreError.status(status)
            }
            handle = created
        }

        let request = Data("{\"operation\":\"get_api_info\",\"payload\":{}}".utf8)
        let data = try Self.call(handle: handle, request: request)

        let envelope: APIInfoEnvelope
        do {
            envelope = try JSONDecoder().decode(APIInfoEnvelope.self, from: data)
        } catch {
            throw PhoenixCoreError.invalidResponse
        }
        guard envelope.ok else {
            guard let error = envelope.error else { throw PhoenixCoreError.invalidResponse }
            if error.kind == "transport" {
                throw PhoenixCoreError.transport(error.message ?? error.code ?? "unknown error")
            }
            throw PhoenixCoreError.application(error.appError?.displayMessage ?? "unknown error")
        }
        guard let result = envelope.result else { throw PhoenixCoreError.invalidResponse }
        return result.contractVersion
    }

    func inspectProject(path: String) throws -> ProjectInspection {
        let request = InspectRequest(contractVersion: 1, payload: .init(sourcePath: path))
        let requestData = try JSONEncoder().encode(request)
        return try reportedCall(request: requestData, sessionID: nil) { data in
            let envelope: InspectEnvelope
            do {
                envelope = try JSONDecoder().decode(InspectEnvelope.self, from: data)
            } catch {
                throw PhoenixCoreError.invalidResponse
            }
            guard envelope.ok else {
                guard let error = envelope.error else { throw PhoenixCoreError.invalidResponse }
                if error.kind == "transport" {
                    throw PhoenixCoreError.transport(error.message ?? error.code ?? "unknown error")
                }
                throw PhoenixCoreError.application(error.appError?.displayMessage ?? "unknown error")
            }
            guard let result = envelope.result else { throw PhoenixCoreError.invalidResponse }
            return result
        }
    }

    func getDiagnostics(sessionID: String) throws -> DiagnosticsSummary {
        let request = DiagnosticsRequest(payload: .init(sessionID: sessionID, diagnosticsLevel: "summary"))
        let data = try Self.call(handle: ensureHandle(), request: JSONEncoder().encode(request))
        let envelope: DiagnosticsEnvelope
        do {
            envelope = try JSONDecoder().decode(DiagnosticsEnvelope.self, from: data)
        } catch {
            throw PhoenixCoreError.invalidResponse
        }
        guard envelope.ok else {
            guard let error = envelope.error else { throw PhoenixCoreError.invalidResponse }
            if error.kind == "transport" {
                throw PhoenixCoreError.transport(error.message ?? error.code ?? "unknown error")
            }
            throw PhoenixCoreError.application(error.appError?.displayMessage ?? "unknown error")
        }
        guard let result = envelope.result else { throw PhoenixCoreError.invalidResponse }
        return result
    }

    func exportSequence(sessionID: String,
                        sequenceID: String,
                        destinationFolder: String,
                        filenameStem: String,
                        recoveryInclusion: RecoveryInclusionPreference?) throws -> ExportSequenceResult {
        let request = ExportSequenceRequest(payload: .init(
            sessionID: sessionID,
            sequenceID: sequenceID,
            destinationFolder: destinationFolder,
            filenameStem: filenameStem,
            collisionPolicy: .generateUniqueName,
            operationID: nil,
            recoveryInclusion: recoveryInclusion
        ))
        return try reportedCall(request: try JSONEncoder().encode(request), sessionID: sessionID) { data in
            let envelope: ExportEnvelope
            do {
                envelope = try JSONDecoder().decode(ExportEnvelope.self, from: data)
            } catch {
                throw PhoenixCoreError.invalidResponse
            }
            guard envelope.ok else {
                guard let error = envelope.error else { throw PhoenixCoreError.invalidResponse }
                if error.kind == "transport" {
                    throw PhoenixCoreError.transport(error.message ?? error.code ?? "unknown error")
                }
                if let payload = error.appError {
                    throw RecoveryOperationError(category: payload.category, diagnosticCode: payload.diagnosticCode,
                                                 displayMessage: payload.displayMessage, technicalMessage: payload.technicalMessage)
                }
                throw PhoenixCoreError.invalidResponse
            }
            guard let result = envelope.result else { throw PhoenixCoreError.invalidResponse }
            return result
        }
    }

    func partialRecovery(sessionID: String, sequenceID: String, inclusion: RecoveryInclusionPreference,
                         destination: String, consent: String?) async throws -> String {
        var payload: [String: Any] = ["session_id": sessionID, "sequence_id": sequenceID,
            "recovery_inclusion": inclusion.rawValue, "destination_folder": destination,
            "filename_stem": "Recovered partial MIDI"]
        if let consent {
            payload["consent_report"] = try JSONSerialization.jsonObject(with: Data(consent.utf8))
        }
        let request = try JSONSerialization.data(withJSONObject: ["operation": "partial_recovery",
            "contract_version": 1, "payload": payload])
        return try reportedCall(request: request, sessionID: sessionID) { response in
            guard let envelope = try JSONSerialization.jsonObject(with: response) as? [String: Any],
                  envelope["ok"] as? Bool == true, let result = envelope["result"] else {
                let object = try? JSONSerialization.jsonObject(with: response) as? [String: Any]
                let error = object?["error"] as? [String: Any]
                throw PhoenixCoreError.transport(error?["message"] as? String ?? "Phoenix refused partial recovery.")
            }
            let data = try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys])
            return String(decoding: data, as: UTF8.self)
        }
    }

    private func reportedCall<Result>(request: Data, sessionID: String?,
                                      interpret: (Data) throws -> Result) throws -> Result {
        let startedAt = ISO8601DateFormatter().string(from: Date())
        let requestObject = (try? JSONSerialization.jsonObject(with: request)) as? [String: Any]
        var report: [String: Any] = [
            "schema_version": 1,
            "started_at": startedAt,
            "app_version": Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "unknown",
            "app_build": Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "unknown"
        ]
        if let requestObject { report["request"] = requestObject }
        defer { Self.saveRecoveryReport(report) }

        do {
            let response = try Self.call(handle: ensureHandle(), request: request)
            let responseObject = (try? JSONSerialization.jsonObject(with: response)) as? [String: Any]
            if let responseObject { report["response"] = responseObject }
            let resultObject = responseObject?["result"] as? [String: Any]
            if let session = sessionID ?? resultObject?["session_id"] as? String {
                do {
                    let traceEnabled = ProcessInfo.processInfo.environment["PHOENIX_FIELD_TRACE"] == "1"
                    let diagnostics = DiagnosticsRequest(payload: .init(
                        sessionID: session, diagnosticsLevel: "full",
                        includeFieldTrace: traceEnabled ? true : nil
                    ))
                    let data = try Self.call(handle: handle, request: JSONEncoder().encode(diagnostics))
                    report["inspection_diagnostics"] = try JSONSerialization.jsonObject(with: data)
                } catch {
                    report["diagnostics_error"] = error.localizedDescription
                }
            }
            let result = try interpret(response)
            report["outcome"] = "completed"
            return result
        } catch {
            report["outcome"] = "failed"
            report["error"] = error.localizedDescription
            throw error
        }
    }

    private static func saveRecoveryReport(_ report: [String: Any]) {
        do {
            let support = try FileManager.default.url(for: .applicationSupportDirectory,
                                                      in: .userDomainMask, appropriateFor: nil, create: true)
            let folder = support.appendingPathComponent("Phoenix/Recovery Reports", isDirectory: true)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                                                    attributes: [.posixPermissions: 0o700])
            let url = folder.appendingPathComponent(UUID().uuidString).appendingPathExtension("json")
            let data = try JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys])
            try data.write(to: url, options: .atomic)
        } catch {
            NSLog("Phoenix could not save a recovery report: %@", error.localizedDescription)
        }
    }

    private func ensureHandle() throws -> phoenix_service_handle_t {
        if handle != 0 { return handle }
        var created: phoenix_service_handle_t = 0
        let status = phoenix_service_create(&created)
        guard status == 0, created != 0 else { throw PhoenixCoreError.status(status) }
        handle = created
        return created
    }

    private nonisolated static func call(handle: phoenix_service_handle_t,
                                         request: Data) throws -> Data {
        var response = phoenix_buffer_t(ptr: nil, len: 0)
        let status = request.withUnsafeBytes { bytes in
            phoenix_call(handle, bytes.bindMemory(to: UInt8.self).baseAddress,
                         request.count, &response)
        }
        guard status == 0 else { throw PhoenixCoreError.status(status) }
        guard let pointer = response.ptr, response.len > 0 else {
            throw PhoenixCoreError.invalidResponse
        }

        let data = Data(bytes: pointer, count: response.len)
        let freeStatus = phoenix_free_buffer(response)
        guard freeStatus == 0 else { throw PhoenixCoreError.status(freeStatus) }
        return data
    }

    private func destroy() {
        guard !destroyed, handle != 0 else { return }
        _ = phoenix_service_destroy(handle)
        destroyed = true
        handle = 0
    }
}
