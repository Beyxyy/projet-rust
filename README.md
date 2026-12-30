# Tactical Arena — Chroniques antiques

Jeu de stratégie au tour par tour réalisé en Rust pour le projet ENSISA IR 3. Deux armées de six unités s’affrontent sur une carte aléatoire de 8 × 8 cases. Chaque camp peut être humain ou IA, avec six profondeurs de recherche et un calcul séquentiel ou parallèle.

L’interface SVG isométrique et l’adaptateur HTTP fournis sont conservés. Toute la logique métier est exécutée par le moteur Rust ; le JavaScript ne fait qu’afficher l’état et transmettre les actions.

## Installation et lancement

Installer une version stable récente de Rust et Cargo, puis :

```sh
cargo run --release
```

Ouvrir [http://127.0.0.1:8080](http://127.0.0.1:8080) dans un navigateur. Le serveur écoute uniquement sur l’interface locale.

Pour chaque camp, l’interface permet de choisir le peuple, le contrôleur humain ou IA, la difficulté et le mode de calcul. « Nouvelle bataille » crée une nouvelle session. La graine facultative reproduit le terrain et le déploiement. Deux humains peuvent jouer sur le même écran ; il n’y a ni compte, ni persistance, ni multijoueur réseau distant.

## Vérification

```sh
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo run --release --example benchmark -- 2
cargo run --release --example benchmark -- 6 --endgame
cargo run --release --example evaluation -- 2
```

La suite contient les 29 tests fournis et 9 tests supplémentaires, soit 38 tests. Les ajouts couvrent notamment l’absence de cumul des bonus, le coût des diagonales, l’atomicité d’un déplacement suivi d’une volée illégale, un état terminal pour l’IA, la garde contre une volée, deux évaluateurs, la concurrence avec des révisions différentes et une partie IA contre IA avec des profondeurs indépendantes.

Un test de fumée HTTP a également validé la création d’une partie, un passage humain, un tour IA et la distribution de l’interface sur `127.0.0.1:8080`.

## Architecture

- `src/model.rs` : contrat JSON, peuples, types d’unités, statistiques, positions, actions et contrôleurs.
- `src/engine.rs` : génération connexe de la carte, déploiement, déplacements, effets, actions légales, application atomique des tours et simulations sans journal.
- `src/ai.rs` : deux fonctions d’évaluation, alpha-bêta exact, ordre tactique des coups, stratégies séquentielle et Rayon, fabrique de contrôleur.
- `src/service.rs` : session partagée, révisions, sémaphore, validation humaine et calcul IA dans `spawn_blocking`.
- `src/main.rs`, `web/` : routes HTTP et interface fournies.
- `tests/rules.rs` : tests de recette fournis, sans affaiblissement.
- `tests/additional.rs` : tests supplémentaires du binôme.
- `examples/benchmark.rs` : comparaison séquentiel/Rayon à profondeur fixe.
- `examples/evaluation.rs` : comparaison des décisions et du coût des deux fonctions d’évaluation.

## Choix techniques principaux

- Les peuples et les types d’unités sont des enums exhaustifs. Les bonus sont recalculés depuis les statistiques de base à chaque appel, ce qui empêche leur accumulation.
- Les points de vie courants sont stockés dans `Unit`, séparément des statistiques permanentes.
- La carte contient quatre rochers et quatre forêts. Un BFS orthogonal vérifie la connexité des 56 cases praticables avant d’accepter une génération.
- Les douze positions initiales sont tirées sans remise dans une liste mélangée de toutes les cases libres, sans zone réservée.
- Les déplacements utilisent un BFS borné à huit voisins. Les deux cases latérales sont contrôlées pour chaque diagonale.
- L’assaut utilise une intersection exacte segment–cases en arithmétique entière, y compris lorsqu’un rocher n’est touché que par un coin.
- `apply_action` valide l’action complète dans `legal_actions` avant toute mutation. Une action invalide laisse donc l’état strictement inchangé.
- L’alpha-bêta ne fixe ni budget de nœuds ni limite de temps. Les six niveaux correspondent exactement aux profondeurs 1 à 6, hors état terminal et coupure alpha-bêta.
- Rayon parallélise uniquement les branches indépendantes de la racine. Les modes séquentiel et parallèle utilisent le même ordre, les mêmes fenêtres et le même départage.
- Le calcul IA est déplacé hors du runtime asynchrone avec `spawn_blocking`. Le mutex n’est pas conservé pendant la recherche ; une révision empêche un calcul ancien de modifier une nouvelle partie.

## Mesures effectuées

Protocole : profil `release`, quatre états et trois répétitions par mode, médiane des durées totales pour quatre décisions. Machine de mesure : Intel Xeon Platinum 8581C à 2,30 GHz, 5 CPU visibles et 4 threads Rayon rapportés. Les décisions séquentielles et parallèles sont identiques.

Fins de partie réduites (`--endgame`) :

| Profondeur | Séquentiel Ts | Rayon Tp | Accélération Ts/Tp |
| ---: | ---: | ---: | ---: |
| 1 | 5,980 µs | 385,289 µs | 0,016 |
| 2 | 11,212 µs | 568,539 µs | 0,020 |
| 3 | 30,713 µs | 467,159 µs | 0,066 |
| 4 | 45,867 µs | 519,982 µs | 0,088 |
| 5 | 31,894 µs | 440,038 µs | 0,072 |
| 6 | 29,175 µs | 478,040 µs | 0,061 |

Sur l’ouverture à profondeur 2, les médianes sont 15,229 ms en séquentiel et 5,451 ms avec Rayon, soit une accélération d’environ 2,79.

Ces mesures montrent que Rayon est bénéfique lorsque les branches racines sont suffisamment coûteuses, mais que son coût de répartition domine sur les très petits arbres. Les durées microsecondeuses sont très variables ; elles ne doivent pas être extrapolées à un plateau complet. Aucun essai n’a été interrompu ni remplacé par des résultats estimés.

La comparaison des évaluateurs sur la position d’ouverture donne environ 13 ns pour le matériel seul et 182 ns pour l’évaluation positionnelle sur cette machine. Sur la position « Archer à protéger » à profondeur 2, les deux évaluateurs ne choisissent pas le même déplacement ; le détail est consigné dans le rapport.

## Limites connues

- Les profondeurs 5 et 6 peuvent être très lentes sur un plateau complet. Les mesures de grande profondeur utilisent donc des fins de partie réduites, comme le recommande le sujet.
- L’évaluation reste volontairement simple : matériel, PV, capacité disponible, garde et menaces à portée de déplacement. Elle ne construit pas de plan stratégique à long terme.
- Le parallélisme ne garantit pas un gain sur les petits arbres.
- Une seule session locale est partagée par les onglets. Il n’y a pas de sauvegarde de partie.

## Rapport

Le rapport est disponible dans [rapport.pdf](rapport.pdf), avec sa source dans [rapport.md](rapport.md). Les noms des étudiants et la répartition personnelle du travail sont à compléter avant le rendu officiel.
