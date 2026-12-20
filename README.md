# servo-nav

Navigateur léger avec une interface de navigation façon **Firefox ESR** (barre d'onglets,
barre d'adresse, menu), construit sur le moteur de rendu web **[Servo](https://servo.org)**
écrit en Rust, avec un **bloqueur de publicités intégré au niveau du moteur** (aucune
extension nécessaire).

## Architecture

- `servo` (crate crates.io) fournit le moteur : `Servo`, `WebView`, `WebViewDelegate`,
  `ServoDelegate`.
- `winit` gère la fenêtre et la boucle d'événements.
- `egui` / `egui_glow` dessinent le « chrome » du navigateur (onglets, barre d'adresse,
  menu) par-dessus la page rendue par Servo.
- L'adblock intercepte chaque requête via `ServoDelegate::load_web_resource` et bloque
  les domaines présents dans la liste de blocage.

## Blocage des publicités

La liste par défaut est embarquée dans `assets/blocklist.txt` (un domaine par ligne,
`code#` pour les commentaires, style hosts). Une liste utilisateur peut la compléter :

- variable d'environnement `SERVO_NAV_BLOCKLIST` (chemin d'un fichier), ou
- `$XDG_CONFIG_HOME/servo-nav/blocklist.txt` (ou `~/.config/servo-nav/blocklist.txt`).

## Aperçu de l'interface

Maquette de l'UI (barre d'onglets, barre d'adresse, menu ☰) : [docs/ui-mockup.svg](docs/ui-mockup.svg),
ovrable dans n'importe quel navigateur.

## Compilation

Le crate `servo` est un moteur complet : la première compilation est longue et peut
nécessiter des dépendances système (voir [book.servo.org](https://book.servo.org)).

```sh
cargo build --release
./target/release/servo-nav
```

## Limites connues

Servo ne supporte pas (encore) les extensions WebExtensions de Firefox ; le blocage de
contenu est donc intégré au moteur plutôt que confié à des extensions.
