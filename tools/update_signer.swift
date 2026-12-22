// Signs figma-plus update feeds with a P-256 key kept in this Mac's Secure
// Enclave. The private key never leaves the enclave: the key file only lets
// this Mac's enclave use it, and every signature needs Touch ID or the login
// password. tools/setup_update_signer.sh builds and installs this tool outside
// the repository, so a later checkout cannot change the installed signer.
//
//   update-signer create --out <key file>     prints the public key (X9.63 hex)
//   update-signer public --key <key file>     prints the public key (X9.63 hex)
//   update-signer sign --key <key file> --message <file>
//                                             prints the DER signature in base64
//
// create --without-user-presence makes a key that signs without Touch ID and
// while the screen is locked. It exists for tests only and must never be used
// for the release key, which signs only while this Mac is unlocked.
import CryptoKit
import Foundation
import LocalAuthentication
import Security

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

func option(_ name: String, in args: [String]) throws -> String {
    guard let index = args.firstIndex(of: name), index + 1 < args.count, !args[index + 1].hasPrefix("--") else {
        throw Failure("missing \(name)")
    }
    return args[index + 1]
}

func hex(_ data: Data) -> String {
    data.map { String(format: "%02x", $0) }.joined()
}

func loadKey(_ path: String, context: LAContext? = nil) throws -> SecureEnclave.P256.Signing.PrivateKey {
    let data = try Data(contentsOf: URL(fileURLWithPath: path))
    return try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: data, authenticationContext: context)
}

// Write the key file once, readable only by its owner.
func writeNew(_ data: Data, to path: String) throws {
    let fd = open(path, O_CREAT | O_EXCL | O_WRONLY | O_NOFOLLOW | O_CLOEXEC, 0o600)
    guard fd >= 0 else {
        throw Failure(errno == EEXIST ? "\(path) already exists; not replacing a key" : "cannot create \(path): \(String(cString: strerror(errno)))")
    }
    defer { close(fd) }
    let written = data.withUnsafeBytes { write(fd, $0.baseAddress, $0.count) }
    guard written == data.count, fsync(fd) == 0 else {
        unlink(path)
        throw Failure("cannot write \(path)")
    }
}

func create(_ args: [String]) throws {
    let out = try option("--out", in: args)
    guard SecureEnclave.isAvailable else { throw Failure("this Mac has no Secure Enclave") }
    guard !FileManager.default.fileExists(atPath: out) else { throw Failure("\(out) already exists; not replacing a key") }
    let test = args.contains("--without-user-presence")
    let flags: SecAccessControlCreateFlags = test ? [.privateKeyUsage] : [.privateKeyUsage, .userPresence]
    let protection = test ? kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly : kSecAttrAccessibleWhenUnlockedThisDeviceOnly
    var error: Unmanaged<CFError>?
    guard let access = SecAccessControlCreateWithFlags(nil, protection, flags, &error) else {
        throw error.map { $0.takeRetainedValue() as Error } ?? Failure("cannot create the access control")
    }
    let key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: access)
    try writeNew(key.dataRepresentation, to: out)
    print(hex(key.publicKey.x963Representation))
}

// The prompt names what is signed, read from the message itself
// (figma-plus-update-v2, version, DMG SHA-256, DMG URL, release page).
func reason(for message: Data) throws -> String {
    guard let text = String(data: message, encoding: .utf8) else { throw Failure("the message is not UTF-8") }
    let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
    guard lines.count == 6, lines[0] == "figma-plus-update-v2", lines[5].isEmpty,
          lines[2].count == 64, lines[2].allSatisfy({ "0123456789abcdef".contains($0) }) else {
        throw Failure("the message is not a figma-plus update message")
    }
    return "sign figma-plus \(lines[1]) (DMG SHA-256 \(lines[2].prefix(12))…)"
}

func sign(_ args: [String]) throws {
    let message = try Data(contentsOf: URL(fileURLWithPath: try option("--message", in: args)))
    let context = LAContext()
    context.localizedReason = try reason(for: message)
    let key = try loadKey(try option("--key", in: args), context: context)
    let signature = try key.signature(for: message)
    print(signature.derRepresentation.base64EncodedString())
}

let args = Array(CommandLine.arguments.dropFirst())
do {
    switch args.first {
    case "create": try create(args)
    case "public": print(hex(try loadKey(try option("--key", in: args)).publicKey.x963Representation))
    case "sign": try sign(args)
    default: throw Failure("usage: update-signer create --out <key> | public --key <key> | sign --key <key> --message <file>")
    }
} catch {
    FileHandle.standardError.write(Data("update-signer: \(error)\n".utf8))
    exit(1)
}
