# servo-nav

Navigateur léger pour **Windows** et **Linux**, avec une interface de navigation façon
**Firefox ESR** (barre d'onglets, barre d'adresse, menu), construit sur le moteur de rendu
**[Servo](https://servo.org)** et un **bloqueur de publicités intégré au moteur** — aucune
extension à installer.

[![CI](https://github.com/evergreen-stack/servo-nav/actions/workflows/ci.yml/badge.svg)](https://github.com/evergreen-stack/servo-nav/actions/workflows/ci.yml)
[![Licence : MPL-2.0](https://img.shields.io/badge/licence-MPL--2.0-blue.svg)](LICENSE)

## Télécharger

| Plateforme | Fichier | Où |
|---|---|---|
| Windows 10/11 (x86_64) | `servo-nav-vX.Y.Z-windows-x86_64.exe` | [Releases](../../releases/latest) — exécutable autonome, rien à installer |
| Fedora / RHEL (x86_64) | `servo-nav-X.Y.Z-1.*.rpm` | [Releases](../../releases/latest) |
| Linux (binaire nu) | `servo-nav-linux-x86_64` | artefacts du workflow **CI** |

Les binaires Windows sont compilés par GitHub Actions sur un runner `windows-latest`
(MSVC) à chaque tag `v*` : voir [`.github/workflows/release-windows.yml`](.github/workflows/release-windows.yml).

## Lancer

```sh
servo-nav --url https://example.com --log info
```

| Option | Effet |
|---|---|
| `--url <adresse>` | page ouverte au démarrage (par défaut, la page d'accueil) |
| `--log <niveau>` | journal de Servo : `error`, `warn`, `info`, `debug`, `trace` |
| `--temoin` | peint un aplat magenta avant la présentation : dit si le chemin OpenGL atteint la fenêtre |

Le journal part sur la sortie d'erreur ; lancé depuis un terminal, il montre ce que le
moteur tente de charger. `--url` accepte aussi une page locale (`file:///…`) ou une
`data:` URL, ce qui distingue un problème de rendu d'un problème de réseau.
## Fonctionnalités

- **Onglets** : nouvel onglet, fermeture, sélection ; chaque onglet a son propre `WebView` Servo.
- **Fenêtre sans décoration** : réduire, agrandir et fermer sont dessinés à droite des onglets ;
  glisser la zone vide déplace la fenêtre, les bords restent redimensionnables.
- **Navigation** : précédent, suivant, rechargement, zoom avant/arrière et réinitialisation.
- **Barre d'adresse intelligente** : une URL est reconnue telle quelle ; un texte sans schéma
  ni point part en recherche.
- **Bloqueur de publicités** au niveau du moteur : les requêtes sont interceptées par
  `ServoDelegate` et les domaines de la liste sont bloqués avant le chargement.
- **Interface** dessinée avec `egui` / `egui_glow` par-dessus la page rendue par Servo,
  dans la typographie d'[alonestars.com](https://alonestars.com) (IBM Plex Sans et Mono,
  embarqués dans le binaire). Le chrome est peint au trait : onglets cerclés, icônes
  vectorielles, barre de chargement, compteur de requêtes bloquées en monospace.

## Raccourcis

| Raccourci | Effet |
|---|---|
| `Ctrl+T` | nouvel onglet |
| `Ctrl+W` | fermer l'onglet courant (ou clic du milieu sur un onglet) |
| `Ctrl+L` | focus sur la barre d'adresse |
| `Ctrl+R`, `F5` | recharger |
| `Alt+←`, `Alt+→` | précédent, suivant |
| `Ctrl++`, `Ctrl+-`, `Ctrl+0` | zoom avant, arrière, 100 % |
| `Échap` | fermer le menu |
## Blocage des publicités

La liste par défaut est embarquée dans [`assets/blocklist.txt`](assets/blocklist.txt)
(un domaine par ligne, style *hosts*, `#` pour les commentaires). Pour la compléter, sans
recompiler :

- `SERVO_NAV_BLOCKLIST=/chemin/vers/liste.txt`, ou
- `~/.config/servo-nav/blocklist.txt` (`%APPDATA%\servo-nav\blocklist.txt` sous Windows).

## En cas de plantage

La fenêtre se ferme et rien ne s'affiche ? Un fichier de rapport est écrit à chaque
panique (fil, emplacement, message, pile d'appels) :

- Windows : `%LOCALAPPDATA%\servo-nav\crash.log`
- Linux : `${XDG_STATE_HOME:-~/.local/state}/servo-nav/crash.log`

Le même texte part sur la sortie d'erreur. Pour voir les journaux du moteur en direct,
lancer depuis un terminal avec `RUST_LOG=info` (servo-nav installe le logger de Servo,
qui lit cette variable).

Corrections de la 0.1.1 et de la 0.1.2 :

1. **Démarrage (0.1.1)** — `tracing_subscriber::fmt::init()` posait un logger global, puis
   `Servo::setup_logging()` tentait le sien (`log::set_boxed_logger`) et paniquait sur
   « Failed to set logger » : la fenêtre se fermait une seconde après son ouverture.
2. **Première navigation (0.1.1)** — la barre d'adresse relisait l'URL du `WebView` en
   gardant un emprunt `RefCell` immuable, puis modifiait `tabs` : panique
   « already borrowed ». L'emprunt est maintenant relâché avant l'écriture.
3. **Textes invisibles (0.1.2)** — les features par défaut d'`egui` 0.38 sont vides :
   sans `default_fonts`, `epaint` n'avait aucune police et n'affichait aucun texte dans
   l'interface. Les polices par défaut (et les pictogrammes monochromes) sont désormais
   embarquées.
## Compiler

Le crate `servo` embarque le moteur complet (SpiderMonkey, WebRender, ANGLE) : la **première**
compilation est longue — comptez plusieurs dizaines de minutes — et demande des outils natifs.

### Windows

Prérequis : Rust stable (`x86_64-pc-windows-msvc`), **Visual Studio Build Tools** (C++),
CMake, Python 3.

```powershell
cargo build --release --locked
.\target\release\servo-nav.exe
```

### Linux (Debian/Ubuntu)

```sh
sudo apt-get install -y build-essential cmake python3 pkg-config m4 \
  libfontconfig-dev libfreetype-dev libasound2-dev libxkbcommon-dev \
  libdbus-1-dev libgl1-mesa-dev libglib2.0-dev libx11-dev libxcb1-dev \
  libxcursor-dev libxi-dev libxrandr-dev libxss-dev
cargo build --release --locked
./target/release/servo-nav
```

## Structure du dépôt

| Chemin | Rôle |
|---|---|
| `src/main.rs` | point d'entrée : fournisseur cryptographique rustls, rapport de plantage, boucle |
| `src/app.rs` | état de l'application, onglets, intégration Servo (`WebView`, délégués) |
| `src/ui.rs` | chrome du navigateur en `egui` (actions : nouvel onglet, navigation, zoom…) |
| `src/adblock.rs` | liste de blocage et `AdBlockDelegate` |
| `assets/blocklist.txt` | liste de blocage par défaut |
| `assets/fonts/` | IBM Plex Sans et Mono (TTF, licence OFL) utilisés par l'interface |
| `docs/ui-mockup.svg` | maquette de l'interface |
| `packaging/servo-nav.spec` | recette RPM |
| `.github/workflows/` | CI (fmt, clippy, build Linux), Release RPM, Release Windows |

## Limites connues

- Servo est un moteur jeune : certaines pages modernes ne s'affichent pas correctement, et
  les **extensions WebExtensions** ne sont pas supportées — d'où le blocage intégré.
- Le support Windows est compilé par la CI mais reste **expérimental** : aucune garantie de
  stabilité graphique selon la carte et les pilotes OpenGL.
- Pas de DRM (Widevine), pas de synchronisation de favoris, pas de lecteur PDF intégré.

## Licence

[Mozilla Public License 2.0](LICENSE). Servo est distribué sous la même licence ; les
dépendances tierces conservent leurs licences respectives.
