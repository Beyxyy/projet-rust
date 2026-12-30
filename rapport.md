# Projet Rust — Tactical Arena

**ENSISA IR 3 — Année 2026/2027**

**Binôme : [noms à compléter avant le rendu]**

## 1. Introduction

L’objectif du projet est de réaliser un jeu de stratégie antique au tour par tour, sans développement graphique, en conservant l’interface isométrique et l’adaptateur HTTP fournis. Deux camps de six unités — deux soldats, deux archers et deux cavaliers — s’affrontent sur une carte aléatoire de 8 × 8 cases. Chaque camp peut être contrôlé indépendamment par un humain ou par une IA.

Le périmètre réalisé comprend la modélisation des huit peuples, la génération reproductible d’une carte connexe, le déploiement aléatoire des douze unités, toutes les règles de déplacement et de combat, les trois capacités spéciales, la victoire et la nullité, une IA alpha-bêta exacte à six profondeurs, sa parallélisation avec Rayon et son intégration à Tokio. Aucune persistance ni aucun multijoueur distant n’a été ajouté.

Le déroulement a suivi une progression verticale : contrat de données, moteur et tests de règles, recherche alpha-bêta, contrôleurs asynchrones, puis mesures et tests de concurrence. Cette organisation a permis de valider chaque couche avant d’ajouter la suivante. Les 29 tests fournis sont conservés et neuf tests supplémentaires ont été écrits.

**Répartition du travail : à compléter personnellement par les deux étudiants, avec les tâches réellement effectuées par chacun.**

Une assistance par Vibe Code (Mistral AI) a été utilisée pour l’implémentation, les tests et la rédaction de ce document. Les étudiants doivent relire, comprendre, valider et personnaliser l’ensemble avant le rendu ; cette assistance est citée conformément à la demande du sujet.

<!-- pagebreak -->

## 2. Architecture

Le programme est séparé en cinq responsabilités. `model.rs` définit le contrat JSON et les types communs. `engine.rs` est la seule source des règles et des actions légales. `ai.rs` contient l’évaluation et la recherche. `service.rs` partage la session entre les requêtes HTTP. Enfin, `main.rs` et `web/` assurent respectivement le transport et l’affichage, sans dupliquer les règles métier.

| Module | Responsabilité | Dépendances principales |
| --- | --- | --- |
| `model` | Peuples, unités, positions, actions, résultat | Serde |
| `engine` | Carte, BFS, coups légaux, transitions | Rand, collections |
| `ai` | Évaluation, alpha-bêta, stratégies | Rayon |
| `service` | Session, révision, sémaphore, calcul IA | Tokio |
| `main`, `web` | Routes HTTP et interface fournie | Axum |

Le flux d’un coup humain est le suivant : le navigateur envoie une action et une révision ; le service verrouille brièvement la session, vérifie le contrôleur et applique l’action après validation ; il renvoie ensuite une vue contenant le jeu, les coups légaux et la nouvelle révision. Pour une IA, le service clone le jeu, libère le verrou, calcule dans une tâche bloquante, puis reprend le verrou pour revérifier la révision et valider le coup.

Les enums sont préférés aux entiers parce qu’ils interdisent les valeurs hors contrat et rendent les `match` exhaustifs vérifiés à la compilation. Ajouter un peuple ou un type impose ainsi de traiter tous les cas, au lieu de propager silencieusement un identifiant invalide. Les noms de variantes constituent également directement le contrat JSON.

`Copy` est dérivé pour les petites valeurs immuables comme `Pos`, `Team`, `Kind` et `Action`, ce qui simplifie leur circulation dans les itérateurs et les simulations. `PartialEq` permet les comparaisons de tests et la validation d’appartenance à `legal_actions`. `Serialize` et `Deserialize` garantissent les échanges HTTP sans convertisseur manuel.

Les PV courants sont stockés dans `Unit.hp`, séparément de `Unit.stats`. Les statistiques décrivent les caractéristiques permanentes et le bonus de peuple ; les PV décrivent l’état mutable de l’unité. Un dégât ne doit donc ni réduire définitivement son attaque ni modifier son bonus. Chaque appel à `People::stats` repart de `Kind::base` puis applique au plus un bonus : répéter l’appel ne cumule jamais les bonus.

<!-- pagebreak -->

## 3. Règles et gestion des erreurs

La génération place quatre rochers et quatre forêts sur les 64 cases. Une candidate n’est acceptée que si les 56 cases praticables restantes sont connexes par les quatre voisins orthogonaux. Le parcours utilise une `VecDeque` pour le BFS et un `HashSet` pour les cases visitées : la file garantit un parcours en largeur, tandis que l’ensemble évite les cycles et permet de comparer le nombre de cases atteintes au nombre total de cases libres. La graine initialise le générateur, donc la même graine reproduit exactement la carte.

Le déploiement mélange toutes les cases praticables avec un second générateur dérivé de la graine, puis distribue les douze premières positions sans remise. Il n’existe aucune zone réservée et les adversaires peuvent être voisins. Les identifiants 0–5 et 6–11 suivent l’ordre soldat, archer, cavalier, avec deux exemplaires indépendants pour chaque type.

Les déplacements utilisent un second BFS, borné par le nombre de points de mouvement. Chacun des huit voisins coûte un point, diagonale comprise. Une case occupée ou non praticable bloque le chemin. Pour une diagonale, les deux cases latérales doivent également être libres, ce qui empêche de traverser l’angle entre deux obstacles. La portée est ensuite calculée depuis la destination avec la distance de Chebyshev.

L’assaut est plus délicat : un rocher bloque le segment entre les centres des cases, même si le segment ne fait que toucher un coin. L’implémentation double les coordonnées pour conserver des centres entiers, puis intersecte le segment avec chaque case du rectangle englobant. Les intervalles paramétriques sont comparés par produits croisés en `i64`, sans arrondissement flottant. Seuls les rochers bloquent l’assaut ; les attaques normales et les volées ignorent les obstacles.

Une `Action::Activate` représente un tour complet : destination facultative et effet. `Wait` n’est généré qu’avec un déplacement, tandis que `Pass` ne sélectionne aucune unité. `apply_action` vérifie d’abord que la partie continue, puis que l’action complète appartient à `legal_actions`. Ce n’est qu’ensuite qu’elle appelle la transition mutable. Un mouvement légal suivi d’une attaque illégale est donc refusé sans déplacer l’unité : la validation est atomique.

`Option<Team>` pour `winner` exprime l’absence de vainqueur pendant la partie ou après un nul. `Result<(), GameError>` pour `apply_action` distingue les refus attendus — partie finie ou action illégale — sans panic et sans mutation. `Outcome`, plus riche, conserve la distinction entre partie en cours, victoire et nul.

Pour éviter deux emprunts mutables simultanés du vecteur d’unités, le code extrait d’abord les données `Copy` nécessaires, comme l’attaque de l’attaquant. Il utilise ensuite des emprunts mutables successifs et limités à une recherche par identifiant : déplacement, cible, puis consommation de la capacité. Aucun couple de références mutables longues vers deux éléments du même `Vec` n’est conservé.

<!-- pagebreak -->

## 4. Recherche alpha-bêta et polymorphisme

Les six difficultés utilisent le même algorithme avec les profondeurs exactes 1, 2, 3, 4, 5 et 6. Il n’y a ni budget de nœuds, ni limite de temps, ni approfondissement itératif. Seuls un état terminal ou une coupure alpha-bêta justifiée écourtent une branche. Une profondeur de 1 évalue les états après un tour complet du camp courant ; chaque niveau supplémentaire ajoute un tour alterné.

```text
alpha_beta(jeu, profondeur, racine, alpha, beta):
    si profondeur = 0 ou partie terminée:
        retourner evaluateur(jeu, racine)
    si jeu.camp_courant = racine:
        valeur = -infini
        pour chaque coup dans ordered_actions(jeu):
            fils = simuler(jeu, coup)
            valeur = max(valeur, alpha_beta(fils, profondeur-1, racine, alpha, beta))
            alpha = max(alpha, valeur)
            si alpha >= beta: interrompre la boucle
        retourner valeur
    sinon:
        valeur = +infini
        pour chaque coup:
            fils = simuler(jeu, coup)
            valeur = min(valeur, alpha_beta(fils, profondeur-1, racine, alpha, beta))
            beta = min(beta, valeur)
            si alpha >= beta: interrompre la boucle
        retourner valeur
```

À la racine, chaque action est évaluée par une fenêtre complète `i32::MIN .. i32::MAX`. Le score maximal est retenu et, à égalité, la dernière action dans l’ordre de la liste gagne. Ce départage est déterministe et identique en séquentiel et en parallèle. L’ordre tactique privilégie les éliminations, puis les attaques, les déplacements, la garde et le passage ; il ne supprime aucun coup et ne change donc pas la valeur exacte du minimax.

Le trait `Strategy: Send` propose `analyze` et fournit `choose_action`. `SequentialStrategy` et `ParallelStrategy` derrière `Box<dyn Strategy>` permettent au service de choisir le mode sans connaître le type concret. La fabrique lit le contrôleur du camp courant : un humain ne produit aucune stratégie, tandis qu’une IA produit la stratégie correspondant à sa difficulté et à son mode. Les deux camps peuvent ainsi avoir des niveaux différents.

La simulation clone le jeu avec un journal vide et applique la transition sans enregistrement. L’état original n’est jamais modifié pendant une recherche. Le test `alpha_beta_agrees_with_minimax` compare les valeurs obtenues à celles d’un minimax sans élagage sur plusieurs profondeurs ; les tests `parallel_equals_sequential` et `exact_search_same_depth_and_decision` vérifient également l’identité des décisions et des rapports.

<!-- pagebreak -->

## 5. Fonctions d’évaluation

Deux évaluateurs ont été construits pour distinguer la qualité des décisions de leur coût. Tous deux sont déterministes, calculés comme une différence entre le camp racine et son adversaire, et vérifient donc `score(Bleus) = -score(Rouges)`. Une victoire vaut +1 000 000 du point de vue du vainqueur, une défaite −1 000 000 et un nul 0. Cette magnitude domine tous les scores non terminaux, dont l’ordre de grandeur reste inférieur à quelques milliers.

Le premier évaluateur, « matériel », additionne pour chaque unité vivante une valeur de type et ses PV restants. Le second, « position », conserve ces termes et ajoute la capacité disponible, la garde active et une estimation des menaces.

| Critère | Matériel seul | Évaluation positionnelle | Justification |
| --- | ---: | ---: | --- |
| Soldat / archer / cavalier | 100 / 90 / 110 | identique | Le cavalier est coûteux à perdre ; l’archer est fragile |
| PV restant | 12 par point | identique | Une unité endommagée a moins de valeur |
| Capacité non utilisée | 0 | +15 | Elle offre une option tactique supplémentaire |
| Garde active | 0 | +8 | Elle réduit le prochain dégât reçu |
| Menace potentielle | 0 | +5 par ennemi à portée + déplacement | Valorise les cibles accessibles après mouvement |

Ces coefficients sont des choix ludiques, pas des mesures historiques. Ils restent petits devant le score terminal et chaque unité vivante conserve une contribution positive : éliminer un ennemi améliore donc strictement le score de son adversaire. La menace est calculée par distances de Chebyshev depuis la position courante, avec une portée élargie du déplacement ; elle ne nécessite pas de simuler tous les déplacements à chaque feuille.

Le matériel seul ignore qu’un archer peut être menacé après un déplacement adverse ou qu’une garde modifie le prochain combat. L’évaluation positionnelle répond à ces situations, mais ses poids restent sommaires : elle ne mesure ni la vulnérabilité exacte après réponse, ni le repos, ni une mobilité complète par BFS. Un score plus riche n’est donc pas automatiquement meilleur ; il faut comparer ses décisions et son coût.

Les tests vérifient la symétrie, la croissance du score après une élimination, la priorité des états terminaux et le nul à zéro. Des tests supplémentaires appliquent les mêmes propriétés à l’évaluateur matériel et vérifient que son usage ne change pas l’égalité séquentiel/parallèle.

<!-- pagebreak -->

## 6. Comparaison expérimentale des évaluateurs

L’exemple `examples/evaluation.rs` construit des positions identiques et appelle `search_report_with_evaluator` à la même profondeur pour les deux fonctions. Les positions couvrent une ouverture, une élimination immédiate, un soldat menacé, un archer à protéger et un cavalier bloqué. Les décisions ci-dessous sont les résultats effectivement obtenus à profondeur 2 en profil `release`.

| Position | Matériel seul | Évaluation positionnelle |
| --- | --- | --- |
| Ouverture | Cavalier 4 en (5,5), assaut sur 11 | identique |
| Élimination immédiate | Archer 2, attaque sur 8 | identique |
| Soldat menacé | Archer 3, attaque sur 8 | identique |
| Archer à protéger | Archer 2 sur place, attaque sur 8 | Archer 2 en (2,4), attaque sur 8 |
| Cavalier bloqué | Cavalier 4 en (1,4), assaut sur 6 | identique |

Dans les trois premières situations, le coup tactique évident domine les deux évaluations : gains matériels ou élimination de l’archer menaçant. Dans « Archer à protéger », l’évaluation positionnelle choisit de se déplacer tout en conservant l’attaque, alors que le matériel seul reste sur place. Ce résultat illustrate l’effet des menaces potentielles, sans prouver que ce coup est toujours optimal.

Le cavalier bloqué rappelle une limite : les rochers sont déjà pris en compte par la légalité de l’assaut, mais l’évaluateur ne possède pas de terme général de terrain. Les deux fonctions peuvent donc choisir un assaut légal sans comprendre toute la valeur stratégique des obstacles. De même, à profondeur 2, une menace lointaine ou une combinaison sur plusieurs tours peut être sous-estimée. Ces mauvais coups possibles doivent être corrigés par de meilleurs critères ou une profondeur supérieure, pas par une coupure arbitraire.

Le coût a été mesuré séparément sur 100 000 appels à la position d’ouverture. Sur la machine de test, le matériel seul prend environ 13 ns par appel et l’évaluation positionnelle environ 182 ns. Ce microbenchmark est optimiste et propre à cette machine, mais il montre le surcoût des parcours d’unités et de distances. Pendant la recherche, la position d’ouverture à profondeur 2 prend également plus de temps avec l’évaluateur positionnel. L’ordre des coups, lui, sert à améliorer les coupures ; il ne doit pas être confondu avec la qualité de l’évaluation des feuilles.

<!-- pagebreak -->

## 7. Concurrence Tokio et Rayon

L’architecture combine deux modèles complémentaires. Tokio gère les requêtes HTTP et l’attente asynchrone ; `spawn_blocking` déplace le calcul CPU intensif hors des threads du runtime. Rayon répartit ensuite les branches indépendantes de la racine sur plusieurs cœurs. L’asynchronisme seul ne signifie donc pas parallélisme : il permet surtout de ne pas bloquer en attendant, tandis que le parallélisme CPU exige plusieurs workers.

`Strategy: Send` autorise le déplacement de la stratégie et du jeu cloné vers la tâche de calcul et entre threads. Le trait reçoit `&Game` parce que l’analyse ne doit pas modifier l’original : chaque simulation possède sa copie. Cette référence partagée est également compatible avec la lecture concurrente des branches Rayon.

Le protocole de `Shared::ai_turn` est le suivant :

1. Acquérir le seul permis du sémaphore, sinon refuser la seconde demande.
2. Sous le mutex, vérifier la révision, l’état de la partie et le contrôleur IA du camp courant, puis cloner le jeu.
3. Libérer le mutex et exécuter la recherche dans `spawn_blocking`, puis attendre son résultat.
4. Reprendre le mutex, revérifier la révision, valider et appliquer le coup, journaliser le camp et la profondeur, incrémenter la révision et produire la vue.

Conserver le mutex pendant toute la recherche bloquerait les consultations et surtout « Nouvelle bataille », tout en sérialisant les calculs. La copie et la double vérification de révision permettent au contraire à une partie d’être remplacée pendant le calcul : le résultat ancien est alors refusé et ne peut jamais modifier la nouvelle session.

Le sémaphore empêche deux calculs simultanés ; la révision empêche deux validations successives avec le même attendu. L’application et l’incrémentation ont lieu sous le même verrou. Ainsi, deux demandes concurrentes ne produisent pas deux coups. Les tests couvrent deux demandes avec la même révision, deux révisions différentes, un tour humain refusé pendant un tour IA et les quatre configurations humain/IA.

Rayon ne parallélise que la racine. Les branches y sont indépendantes et assez grosses pour amortir la répartition ; paralléliser chaque nœud récursif multiplierait les tâches et nécessiterait de partager ou de copier les bornes alpha/bêta. Chaque branche racine utilise sa propre fenêtre complète, sans verrou global, ce qui garantit le même résultat exact dans les deux modes.

<!-- pagebreak -->

## 8. Évaluation expérimentale des performances

Le protocole utilise le profil `release`, quatre états et trois répétitions pour chaque mode. Le benchmark vérifie que les décisions Rayon sont égales aux décisions séquentielles. Les tableaux reportent la médiane des trois durées totales pour quatre décisions, et non une moyenne inventée. La machine expose 5 CPU Intel Xeon Platinum 8581C à 2,30 GHz ; Rayon rapporte 4 threads.

Sur des fins de partie réduites, les mesures obtenues avec `cargo run --release --example benchmark -- <profondeur> --endgame` sont :

| Profondeur | Ts séquentiel | Tp Rayon | S = Ts/Tp |
| ---: | ---: | ---: | ---: |
| 1 | 5,980 µs | 385,289 µs | 0,016 |
| 2 | 11,212 µs | 568,539 µs | 0,020 |
| 3 | 30,713 µs | 467,159 µs | 0,066 |
| 4 | 45,867 µs | 519,982 µs | 0,088 |
| 5 | 31,894 µs | 440,038 µs | 0,072 |
| 6 | 29,175 µs | 478,040 µs | 0,061 |

Sur ces arbres minuscules, le coût de création et de coordination des tâches Rayon domine largement le calcul. L’accélération est donc inférieure à 1. Les durées non monotones et leur variance rappellent que quelques microsecondes ne constituent pas une mesure stable de la complexité algorithmique.

Sur l’ouverture à profondeur 2, commande `cargo run --release --example benchmark -- 2`, les médianes sont 15,229 ms en séquentiel et 5,451 ms en Rayon. L’accélération vaut environ 2,79 sur 4 threads. Les branches sont ici suffisamment coûteuses pour amortir la répartition, sans que ce résultat garantisse un gain sur une autre machine ou une autre position.

Les profondeurs 1 à 6 ont été mesurées sur des fins de partie adaptées. Les profondeurs 5 et 6 n’ont pas été extrapolées à un plateau complet, où leur coût peut devenir très élevé. Aucun essai interrompu n’est présenté comme un résultat et aucune valeur manquante n’a été inventée. Pour reproduire les mesures, il faut indiquer le matériel, le nombre de threads Rayon, la commande exacte et refaire plusieurs répétitions.

<!-- pagebreak -->

## 9. Tests, difficultés et conclusion

La recette obligatoire est couverte par les 29 tests fournis : huit peuples et bonus, douze unités et positions uniques, carte connexe reproductible, huit voisins et coins bloqués, Chebyshev, tour composé, atomicité, capacités uniques, assaut et rochers, repos et passage, victoire et nul, six profondeurs, concordance avec minimax, égalité séquentiel/parallèle, contrôleurs et concurrence. Aucun test fourni n’a été affaibli.

Neuf tests supplémentaires ont été ajoutés : non-cumul des bonus, coût de deux diagonales de cavalier, refus atomique d’un déplacement suivi d’une volée illégale, recherche sur état terminal, garde contre une volée, concurrence avec révisions différentes, symétrie de l’évaluateur matériel, égalité parallèle pour les deux évaluateurs et partie IA contre IA avec des profondeurs indépendantes. Résultat obtenu : **38 tests réussis**, avec `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings`. Un test de fumée HTTP a aussi validé création de partie, passage humain, tour IA et distribution de la GUI en boucle locale.

Les principales difficultés résolues sont l’intersection exacte de l’assaut aux coins, la validation atomique d’une action composée, les emprunts mutables successifs sur le vecteur d’unités et la prévention des doubles validations concurrentes. Les tests de minimax et les positions tactiques ont permis de distinguer les erreurs de règles des choix simplement discutables de l’heuristique.

Les limites restantes sont assumées : évaluation tactique simple, absence de terme général de mobilité ou de terrain, coût élevé des profondeurs 5 et 6 sur plateau complet et contre-performance de Rayon sur les très petits arbres. Des pistes d’amélioration sont une menace calculée après déplacement réel, une mobilité mise en cache, un ordre de coups plus précis et des mesures sur davantage de positions. Elles ne doivent pas être ajoutées sans comparer à nouveau qualité et coût.

Les ressources utilisées sont le sujet, la documentation et le style guide Rust, ainsi que les documentations Serde, Rand, Rayon, Tokio (`spawn_blocking`, `Mutex`, `Semaphore`) et Axum. L’assistance Vibe Code (Mistral AI) est déclarée en introduction.

**Contribution personnelle de chaque étudiant : [à compléter avec les tâches, vérifications et explications réellement fournies par chacun].**

En conclusion, le moteur, les six niveaux exacts, les deux modes de calcul et l’intégration asynchrone sont fonctionnels et validés par la suite de tests. Le projet privilégie des transitions simples et vérifiables ; les mesures montrent surtout que la qualité de l’évaluation et la granularité du parallélisme comptent autant que la profondeur affichée.
