# Security

## Reporting a problem

If you find a security problem in this repository's code or releases, report it privately through the
repository's **Security** tab (Report a vulnerability). If that is not available to you, open an issue that says
only that you have a security report, without the details, and you will be given a private way to send them.

## Checking a release

Every release publishes `hle-d3d12-amd-setup.exe`, `hle-d3d12-amd-windows-x64.zip`, `hle-release.json` and
`SHA256SUMS.txt`. The setup is the same program as `target\release\hle-launcher.exe` in the zip (same bytes, same
SHA-256), and it shows its own SHA-256 before it does anything.

1. **SHA-256.** Compare the file you downloaded with the table below and with the release's `SHA256SUMS.txt`:

   ```powershell
   Get-FileHash .\hle-d3d12-amd-setup.exe
   ```

2. **Properties.** From 2026-12-08 (second release) on, the program's Properties, Details tab, show its name
   (hle-d3d12-amd), its version and the source commit it was built from.
3. **Antivirus.** Each file is scanned with Windows Security before upload, and its VirusTotal report is linked
   below by SHA-256. You can upload the file to VirusTotal yourself too.
4. **Source.** Everything in a release is built from this repository: the commit is in the program's
   Properties and in the release notes.

## Releases

| Release | Setup SHA-256 | Zip SHA-256 | Windows Security | VirusTotal (setup) |
|---|---|---|---|---|
| v2026.12.09.2034 | `c6b91578534b0e6c105b1c7853f9d44329ee855e55b4f0065c2a91dcd5b28eec` | `705426bae189add6d8befac950f5cf21f95ed68244dc0efffd763988e2ee8e8d` | no threats (signatures 1.465.15.0) | [0/93](https://www.virustotal.com/gui/url/717d063727c4de98b350cb67a166f7ca1749121d8d68e052cc1b578d66569a96), scan of the download link (the file it serves) |
| v2026.12.09.1914 | `6729865ea98d1b3782066cf67692745a118f49a69c41f8b10603d604127eba6e` | `fa1b0b187a6967445e809806c030d23fffdb0a56c77929bd9739a9c2e4b737c7` | no threats (signatures 1.465.15.0) | [0/93](https://www.virustotal.com/gui/url/a70b1a557795938b90e8764319c34e1ee7b305e31251fd40c5f275b03413c03d), scan of the download link (the file it serves) |
| v2026.12.09.1827 | `5342ed9f502668c33f53efe5a6c5bf53646d7debb2f79dd2fa067ae762472162` | `85c74daf1bd667fc6eb9637866941259e4a9d46056cc23f34050f4f56846f166` | no threats (signatures 1.465.15.0) | [0/93](https://www.virustotal.com/gui/url/ffd893c0900049e8be43e84eba7c067897e153d2f34b6082a67d9b56bce0969f), scan of the download link (the file it serves) |
| v2026.12.09.1732 | `b18248295f51126380d24e691a89cf68e21052408449c44b25f6cbdd47b8d332` | `0eeb41c0a78a8dbc93d9dc49b28c27e8ccc5317d61d5a644e778e548ac87b9ce` | no threats (signatures 1.465.15.0) | [0/93](https://www.virustotal.com/gui/url/1d318eedbcc1beb37aff485dd460dae7f225428f189a4ecf798a644f0aac9d9f), scan of the download link (the file it serves) |
| v2026.12.09.1131 | `eeb0e67ad0dacb0ce7a5d5e494352e409ea6acec5879c07e2912b26e846a6d33` | `4cdb7159b7d8a680d985e81c657fda8d810784a6bb33f929357257577ca62020` | no threats (signatures 1.465.15.0) | [2/54](https://www.virustotal.com/gui/file/eeb0e67ad0dacb0ce7a5d5e494352e409ea6acec5879c07e2912b26e846a6d33), machine-learning and heuristic labels only (SecureAge, Trapmine); zip [0/67](https://www.virustotal.com/gui/file/4cdb7159b7d8a680d985e81c657fda8d810784a6bb33f929357257577ca62020) |
| v2026.12.08.1852 | `628d2a3b1612fd23272c3c192da0d2cba7c8b4424c47c6ba02449cf1a076fda3` | `4d50acd00bb50478a42d016b29b6ab4fd0055eeaae1ad9fca68eee2614ffb472` | no threats (signatures 1.463.660.0) | [1/69](https://www.virustotal.com/gui/file/628d2a3b1612fd23272c3c192da0d2cba7c8b4424c47c6ba02449cf1a076fda3), machine-learning label only (Windows Security's engine `Wacatac.B!ml`) |
| v2026.12.08.1835 | `f17a88586f2b5197e7fcbdcaead48dbf0d7e181e2dc9448502ce5949860640e5` (same as 1816) | `fa25eb07b7097edc94ad8eb77455e7a08ae61735cea3f274b8e88fa0b07fd736` | no threats (signatures 1.463.660.0) | [2/69](https://www.virustotal.com/gui/file/f17a88586f2b5197e7fcbdcaead48dbf0d7e181e2dc9448502ce5949860640e5), the same file as 1816 |
| v2026.12.08.1816 | `f17a88586f2b5197e7fcbdcaead48dbf0d7e181e2dc9448502ce5949860640e5` | `ca7ee5b6ffb80822d5354acf063cfdf9715664076557663fdadf79b2f6107c62` | no threats (signatures 1.463.660.0) | [2/69](https://www.virustotal.com/gui/file/f17a88586f2b5197e7fcbdcaead48dbf0d7e181e2dc9448502ce5949860640e5), machine-learning labels only (Windows Security's engine `Wacatac.B!ml`, SecureAge) |
| v2026.12.08.1717 | `dccdd66649127b8bee42adaca2773cdd6c7f0660afc011433a14a3d51d0db97f` | `ca2d9e7a24a21e71628bb7eb1f7a26ab6db1b26227421c785c91bc13e64319c5` | no threats (signatures 1.463.660.0) | [4/67](https://www.virustotal.com/gui/file/dccdd66649127b8bee42adaca2773cdd6c7f0660afc011433a14a3d51d0db97f), machine-learning labels only |

## About antivirus detections

The programs are not signed with a paid certificate, so Windows may say the publisher is unknown ("Windows
protected your PC": More info, Run anyway), and a few antivirus engines that judge new files by machine learning
(labels ending in `!ml`, or "malicious confidence") may flag them. Those are guesses from the file's traits (new,
unsigned, downloads a zip and makes a shortcut), not a known threat. The first release's setup carried a
PowerShell script inside it and had no version information; from the second release on, the setup does the
download, the SHA-256 check and the install itself and carries its version information and manifest, which is
what brought the count down. Each row above gives the count as it was when the release was published; the link
always shows the current one.
