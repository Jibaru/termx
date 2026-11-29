/**
 * Paths that reach another machine, or a device, when they are only looked
 * at. On Windows, checking whether `\\host\share\x` exists connects to
 * `host` and offers it the user's credentials (NTLM): a program printing
 * such a path, or a README with such an image, must never make termx look
 * it up. The Rust side refuses them too; this is the frontend's half, so
 * that they are never even sent.
 *
 * Everything is decoded and its separators unified first, so that
 * `/%5Chost%5Cshare`, `/\host\share` and `\/host/share` are all seen as
 * the `//host/share` they become.
 *
 * Refused:
 *
 * - UNC paths and their spellings: `\\host\share`, `//host/share`,
 *   `/\host`, `\/host`, and Windows device and long-path prefixes
 *   (`\\?\`, `\\.\`, `\??\`), which can name a UNC path as well.
 * - `/Network/…` on macOS, the machines of the network, as the Rust side
 *   refuses it too.
 * - `/net/…`: the automounter of macOS (and of Linux with autofs) mounts
 *   `/net/<host>/…` from that host on first access, so looking there is a
 *   network request to a host the text chose.
 *
 * Allowed: `/Volumes/…` on macOS. It holds local disks too (external
 * drives, disk images), and a network share only appears there once the
 * user mounted it: looking at it reaches no host that was not chosen by
 * the user, and refusing it would take links away from every external
 * drive.
 */

/** How many rounds of percent-decoding are undone: `%255C` is `%5C` is `\`. */
const DECODE_ROUNDS = 3;

/** `path` decoded and with `/` for every separator, as a file system would read it. */
export function canonicalPath(path: string): string {
  let decoded = path;
  for (let round = 0; round < DECODE_ROUNDS && /%[0-9a-f]{2}/i.test(decoded); round++) {
    try {
      decoded = decodeURIComponent(decoded);
    } catch {
      // Not valid percent-encoding: what remains is read as it is.
      break;
    }
  }
  return decoded.replace(/\\/g, "/");
}

/** Whether `path` names something on another machine, or a device. */
export function isNetworkPath(path: string): boolean {
  const canonical = canonicalPath(path.trim());
  // `\\host`, `//host`, `/\host`, `\/host`, `\\?\`, `\\.\`.
  if (canonical.startsWith("//")) return true;
  // `\??\UNC\host`, the native spelling of NT.
  if (canonical.startsWith("/??/")) return true;
  // A drive letter may be followed by a UNC path once decoded: `C:\\host`.
  if (/^[A-Za-z]:\/\//.test(canonical)) return true;
  // The automounter: `/net/<host>/…`; and `/Network`, where macOS lists
  // the machines of the network.
  if (/^\/(net|network)(\/|$)/i.test(canonical)) return true;
  return false;
}

/** Whether a `file://` URI points at another machine: a host other than `localhost`. */
export function isRemoteFileUri(uri: string): boolean {
  const match = /^file:\/\/([^/]*)(.*)$/i.exec(uri.trim());
  if (!match) return false;
  const host = canonicalPath(match[1] ?? "");
  if (host !== "" && host.toLowerCase() !== "localhost") return true;
  return isNetworkPath(match[2] ?? "");
}

/**
 * Whether a path a file links to could become one on another machine once
 * joined to where the file is: a network path itself, or one with a `//`
 * anywhere (`../../\\host\share` climbs to the root and names a host).
 * No relative link a person writes needs one.
 */
export function isSuspiciousLink(path: string): boolean {
  return isNetworkPath(path) || canonicalPath(path).includes("//");
}
