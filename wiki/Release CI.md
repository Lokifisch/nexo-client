# Release CI

Tag-driven: `git tag vX.Y.Z && git push --tags` runs `.github/workflows/release.yml`, which fails if tag and `Cargo.toml` disagree. It builds Linux and Windows binaries, the Inno Setup installer, and amd64/arm64 `.deb` packages; each release also bumps the AUR packages. The apt repo is served from `nexomc.dev/apt`.

Asset names are a contract with [[Launcher Self Update]] and the download routes on the [[Website]]. The mod has no CI: [[Release Process]]. Install locally with `make install-user` ([[Client Testing]]).
