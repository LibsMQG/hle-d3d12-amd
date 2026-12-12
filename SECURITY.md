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
| v2026.12.12.0031 | `d37a5ef97086ad6eec7ab5851be3e796d775ba1432a2c8e5e3767cafdffb8a71` | `02096c104b6bf7cff4de80b368ea1055484bb09ed7a2ec12d7271584c4d7cf41` | no threats | [0/93](https://www.virustotal.com/gui/url/a95342520f5a280eb61d43335ed85b57a9552274b4f5ff2ac31e5e3e014897ae), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/9af5694c323f81232d0fbf2c90125ab14682cfddb72efa4755ad836043f03720) |
| v2026.12.11.2332 | `bead96ab984e145b0a9a414bf275e75e41104a728dd61fc8722967fd8a86fd2e` | `d048c8ec407482acd7f537ce875389ed05833de8269264a5d9cbb738a176150b` | no threats | [0/93](https://www.virustotal.com/gui/url/d5db1857f8c32f2c38fee2ab75b63a4a8416d04101f6d0ed235d88dbe6ffe003), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/ede659980b2e0d136e8f6958fe4a867f98204d30e6cd03f39d143d67d4b17329) |
| v2026.12.11.1916 | `59104e173cf5df35429d3e1e344a443200b15443cb9dcdf27dc8d898f7689a41` | `d1aa53326ceac28be35dfa34c03546a0d05d284a0f0ec1cc7cbe4326c673f329` | no threats | [0/93](https://www.virustotal.com/gui/url/ce757adbfa4cb8b54f4716165377ed8fc4cd491dc52f756771cd26bb330373aa), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/839905f6baf4f65d2d432b4b42da7843223c86ff04c8b64347fe0da671abd10b) |
| v2026.12.11.1837 | `3c8a18a7e4f1fd0168777b97d7d3d01d47a04694058927a2c7e6e895275c8f6c` | `42ff504951471dcd096a15a0ecec518b1a44fa71e5d6610a1a7094d8800067bb` | no threats | [0/93](https://www.virustotal.com/gui/url/9a7c536ab8e3a38c6d9e2c51c5ffbd70c6769e72fa2fbbb589acdbe19fc68927), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/2d1db737ac58f391564a37c534820c3c18eb1718a711871c610b126dbbea5aa8) |
| v2026.12.11.1659 | `982e83fc2bceec0f3261220480b5bb5574c7ef698fad1198f9ffb2ec09a4204f` | `093b51d7e0f21bcea3d977a0f1557a27babb4c6b543c9323ca383e33ee69c779` | no threats | [0/93](https://www.virustotal.com/gui/url/a514e02142483cb00ad43453a44360273c78e4b3d07f0d0fc96bae6425a40a87), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/353482facf004d2a7e3a38a20be8c53bd063add273236f684143c364fe970c0f) |
| v2026.12.11.1458 | `edcc02c5bd788ecb21886ea54947c8e0d3e2b8b91b25708f9c38cdaf50803fff` | `624478234b5d3a6a4b751560f7c64bed486cc22231afec87c498a0ece133ed32` | no threats | [0/93](https://www.virustotal.com/gui/url/f3c7e742dca2cb8cc801d712acc1da489f8269d54002c89a5e1c8a502b808883), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/f63deab6cbf6fed4add5fac5e315e9330bb1ac77eecbe639cad7b700138abefd) |
| v2026.12.11.1428 | `186d9ce17cbe1b85d1e6bdd1d1af98aa5127e62c7ea60497c20bf12ac8d8d734` | `4292bdc5166ad6f735594b63303ac5b55f0456566e9773e3ecdd5f3834dd2690` | no threats | [0/93](https://www.virustotal.com/gui/url/5687c174b3de895f82d3bfaedb1e8ca961fb917a7bf0639a5125b9817792c92b), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/5a2a62e778cf255eeb5f0899d9954e02951799e5fcbf9fcb4c6fbc0dd33df083) |
| v2026.12.10.2127 | `ebef523521a1be0161ef0e00f59c230813d75d15af67a80a7317ffc196fb93b8` | `c81d364b7fc61c695989ec6506047afbb1b8889b0e169aea42282f2de635f601` | no threats | [0/93](https://www.virustotal.com/gui/url/ae777ae21976cec360e1f4885d64db5c0c7361d2b1a6e47a4f21ace51a0cfe40), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/b7f9fc81e349251c7b15ced1425f12af66d67cf589136ba8e4438cc3fac391cb) |
| v2026.12.10.2028 | `2def6a8858fe4a8d5873635407d21ffc6ed85f7c9fa524f210f2af2e40e80b88` | `3514295d2800a1412c0823e4d83d1eb578818d1fb0bfa007fd264128d4405275` | no threats | [0/93](https://www.virustotal.com/gui/url/655bc36c72b95889a5050dd355640d33bd68a7cbc02d6cd8626a380762b4906b), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/624946e812ddc53172aec4f757dddffa2f3f82e2619620b2f2da9957446b9b11) |
| v2026.12.10.1958 | `53bff5af3a34f032c0a11c28f7aa5f575b648db8d6e20855e8fd395cfcadbca0` | `01cef896fc03a9536d2d3e4f332a52409473ec7a620b29ddc8ab4016b4c2224a` | no threats | [0/93](https://www.virustotal.com/gui/url/b657e5fcb3c56bc14aded10dd5cc9fe9d035c0c8a5c04c7018d00a1364e4f0ff), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/522493a68ff66c9a010e7ffd8a82d68e20a0af270e12d01c58a9a3ab2b6834ca) |
| v2026.12.10.1734 | `0cc48becafe0ad768521d55d1326e602b628e3802d001288ec64fbd2544afd3d` | `be136f0f98bcc4cf79383936a378f533e3e373317bfe5b7c80f6d42ddb1ce8b1` | no threats | [0/93](https://www.virustotal.com/gui/url/04cd8016a71aed71176b112017d6173be5bd1e3f76694c2ce51fcb98f28aec2a), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/1751674cb54ec188e0cb7f645e1ed4881dd278041a97fdf47915b430beef2582) |
| v2026.12.10.1449 | `8bf35e5b4a03424c408c4ed66b20357da0910dd559dbf320b5316835182258c3` | `78440dee4d6c8fc6200d55c6590bafc7aa94293e05ca4be7994451f53bf290f7` | no threats | [0/93](https://www.virustotal.com/gui/url/88986e1d0e5afcd8a8ff734cb2ff8b23efc2bb1e9d0f7de26978b3399daacc8b), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/16fe2ed54835bc90433a45b43ccddd053cd07842f9132bd11fcbd5a8b445359f) |
| v2026.12.10.1342 | `b1a3d763fc76a9b7bd41b2ba98b8b3f3ec76d8d24ff2378e422be9604822753f` | `2df520d4a31010a2b1c494596cd233ef5b9b5ba71e6db625c4b14a6f727c81fe` | no threats | [0/93](https://www.virustotal.com/gui/url/2c6c8186ed95194eee60606f3b6aa82c10ec3977a2c69e1a252d2c9a7b972a31), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/4ee104b50117cabd7d5761da6b0dec91d5f9476469b736d2de4c72b15aa52fb6) |
| v2026.12.10.1116 | `f06ee09695b95793d7076734da0b205d11f0f952e9e291d199e4036d153ef2a0` | `3bcef1d690d1a45d911d051da4b0d4a6289129affc29080dec8c8d64a3429389` | no threats | [0/93](https://www.virustotal.com/gui/url/e0557203071f3d70e868101733b2355e65b31b67ad3e9f53100ac554727599bb), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/a8333aa73e855abc9b7f2ce102986656a682ec1bd5e8a70859c07af6d34fb986) |
| v2026.12.10.0914 | `0df350d21394ac46f11fadbd728b22c25feecad6f6b8bca4a29e9c455fc99617` | `4c7a13fd58212a48100eb0427c52240b21b91428280466e190b06e5238594491` | no threats | [0/93](https://www.virustotal.com/gui/url/d2253a8a23d6d15b6a6403c37b3fc88ae3d3680f13f5f9cd7cb7432368aa41a2), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/618ac9e2c9ff74cab8eb77753fe8ff7f332b1940dc890a6a5082ed3d16146076) |
| v2026.12.10.0814 | `fae0a7a8cc42ddc7f65fe0614968f275276f18dc54934ddedb95382562fae767` | `a1b30037aac88e2910e07bed7e08952a502d1fb0b581b6d6c06c28b5776d1447` | no threats | [0/93](https://www.virustotal.com/gui/url/0efce80ec9e57615ed554eff2b743eb59b985adf9747317492fe5111cb05367a), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/19a8fba668518cb854c5ad9024ccf4e26edb690e0e78fbea3d7964f32eca0563) |
| v2026.12.09.2301 | `fcedc544e41d40d2480f3c769cce81dbc6a19b0c3916831eee81f06d062fef02` | `a9ff6d6cd9f94610b6e64de464417837135d2c1f78dd9ab249f84a04ded22459` | no threats | [0/93](https://www.virustotal.com/gui/url/a59ce5431999fa74e4098c6fc0c85d7242a183ea4171dc435aec426647d29ff0), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/bc2e41c213a1aac95865e02bb2b8428b655d9f0c6c14d67e45b329f9a5886475) |
| v2026.12.09.2100 | `9970cbebdbff76e801195cdb1116058f738a67cf05bd6269b9733904bc81d13b` | `4a1b09e2ecf0ad4826f18372979b3d0359bb85b5c90575b792dfc04ed3a11f6b` | no threats | [0/93](https://www.virustotal.com/gui/url/232bab4744d79aac153723b49c782814ae79169f68501f31b578124f8a48d569), scan of the download link (the file it serves); zip [0/93](https://www.virustotal.com/gui/url/b5d79f0fc0c534fe9e120443efd1cb8ce2f61ac5bbeaedca72e91bd760dd71ba) |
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
