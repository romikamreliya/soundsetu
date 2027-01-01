# 0005: Updates inside the app

2027-01-01

**The app asks GitHub at its start and then once a day**, and shows an "Update" button if there is something
newer. It never downloads or installs by itself: a call must not end because of an update.

- It reads `SHA256SUMS.txt` and `SHA256SUMS.txt.sig` from `releases/latest/download`. No GitHub API, so no
  limit per hour. Drafts and pre-releases are never "latest", so they are not offered.
- **The list is signed with the key of the Android app** (RSA 4096, PKCS #1 v1.5, SHA-256). The engine has the public half
  in `release-key.der`. Somebody who can only replace files on GitHub cannot offer a fake version. The
  version number comes from the signed file names, so an old list does not count as new.
- Why no second key: one more key to lose or leak, for the same person and the same repository.
- Windows: the Setup file runs with `/SILENT`, ends the app with `--quit` and opens the new one.
- Android: its own installer asks the user, and checks the key again.

- A firewall can allow the sound in the local network and still refuse the internet, as ESET did on the
  first PC (2027-01-01: "Access is denied"). So the app names the firewall when it cannot reach GitHub, and
  tries again after an hour.

To try the whole way without a release: build with `--dart-define=UPDATES=http://127.0.0.1:8123` and serve
a folder with the files of a higher version and a signed list there.
