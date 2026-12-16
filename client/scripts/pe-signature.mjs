// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
// Removes the Authenticode signature from a Windows PE file (what
// "signtool remove /s" does). The SEA build copies the signed node.exe and
// injects the app into it; the copied signature then no longer matches, and
// MSIX signing rejects packages that contain a PE with a broken signature.

const SECURITY_DIR = 4;

/** Returns the PE bytes without a signature, or the input when unsigned. */
export function stripSignature(buf) {
  if (buf.length < 0x40 || buf.readUInt16LE(0) !== 0x5a4d) throw new Error("not a PE file");
  const pe = buf.readUInt32LE(0x3c);
  if (pe + 24 > buf.length || buf.readUInt32LE(pe) !== 0x00004550) throw new Error("not a PE file");
  const opt = pe + 24;
  const magic = buf.readUInt16LE(opt);
  const dirs = magic === 0x20b ? opt + 112 : magic === 0x10b ? opt + 96 : -1;
  if (dirs < 0) throw new Error("unknown PE optional header");
  const count = buf.readUInt32LE(dirs - 4);
  if (count <= SECURITY_DIR) return buf;
  const entry = dirs + SECURITY_DIR * 8;
  const offset = buf.readUInt32LE(entry);
  const size = buf.readUInt32LE(entry + 4);
  if (offset === 0 && size === 0) return buf;
  if (offset + size !== buf.length) throw new Error("signature is not at the end of the file");
  const out = Buffer.from(buf.subarray(0, offset));
  out.writeUInt32LE(0, entry);
  out.writeUInt32LE(0, entry + 4);
  return out;
}
