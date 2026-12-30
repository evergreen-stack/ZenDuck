Name:           servo-nav
Version:        0.1.1
Release:        1%{?dist}
%global debug_package %{nil}
Summary:        Lightweight browser with a Firefox-ESR-like UI on the Servo web engine
License:        MPL-2.0
URL:            https://github.com/evergreen-stack/servo-nav
Source0:        %{name}-%{version}.tar.gz

%description
servo-nav is a lightweight web browser built on the Servo web rendering
engine (Rust). It provides a Firefox-ESR-like navigation UI (tab strip,
address bar, menu) drawn with egui over the Servo webview, with built-in
network-level ad blocking (no extensions required).

%prep
%autosetup

%build
export RUSTFLAGS="-Copt-level=2 -Cdebuginfo=0 -Ccodegen-units=16"
export CARGO_BUILD_JOBS=4
cargo build --release --locked

%install
install -Dpm 0755 target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dpm 0644 assets/blocklist.txt %{buildroot}%{_datadir}/%{name}/blocklist.txt

%files
%{_bindir}/%{name}
%{_datadir}/%{name}/blocklist.txt

%changelog
* Tue Dec 30 2026 servo-nav <noreply@evergreen-stack> - 0.1.1-1
- Corrige le plantage au demarrage (logger global unique)
- Corrige le plantage a la premiere navigation (emprunt RefCell)
- Rapport de plantage ecrit dans le dossier d etat de l utilisateur
* Sun Dec 20 2026 servo-nav <noreply@evergreen-stack> - 0.1.0-1
- Initial RPM package
