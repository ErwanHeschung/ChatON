# Protocole ChatON — v0

ChatON est un client **compatible Nostr**. Ce document ne redéfinit pas Nostr : il renvoie aux NIP (https://github.com/nostr-protocol/nips) et ne fixe que les choix propres à ChatON. En cas de doute, la NIP fait foi, sauf écart écrit ici.

Contrat entre implémentations : [`test-vectors/events.json`](test-vectors/events.json). `core` (Rust) et `server` (Go) doivent reproduire **à l'octet près** `serialized`, `id` et `sig` de chaque vecteur.

## 1. Événement

Format NIP-01, sans modification :

```json
{
  "id": "<sha256 hex de la sérialisation>",
  "pubkey": "<clé publique x-only, 32 octets hex>",
  "created_at": <secondes unix>,
  "kind": <entier>,
  "tags": [["nom", "valeur", ...], ...],
  "content": "<chaîne>",
  "sig": "<signature Schnorr BIP-340, 64 octets hex>"
}
```

- Courbe secp256k1, signatures **Schnorr BIP-340**. Tout l'hexadécimal est en minuscules.
- `sig` signe l'`id` (32 octets), pas le JSON.

### Sérialisation (calcul de l'`id`)

`id = sha256(UTF-8( [0,<pubkey>,<created_at>,<kind>,<tags>,<content>] ))`

- JSON **sans aucun espace** ni retour à la ligne.
- Dans les chaînes, échapper **uniquement** : `"` → `\"`, `\` → `\\`, saut de ligne → `\n`, retour chariot → `\r`, tabulation → `\t`, retour arrière (U+0008) → `\b`, saut de page (U+000C) → `\f`.
- Tout le reste est écrit **tel quel en UTF-8**, y compris les emoji, les accents, `/`, `<`, `>`, `&`, U+2028 et U+2029. Pas de `\uXXXX`.
- Les autres caractères de contrôle (U+0000–U+001F hors ceux listés) ne sont pas définis par NIP-01 et les implémentations divergent. **ChatON ne les produit jamais** : `core` les retire du contenu et des tags avant de signer.
- U+0008 et U+000C font partie de la règle, mais certaines bibliothèques ne les échappent pas (`fiatjaf.com/nostr`, celle du serveur, au commit épinglé) et calculent alors un autre `id`. `core` les retire donc aussi, et le relais ChatON **refuse** tout événement qui en contient. Les vecteurs restent conformes à NIP-01 : `genvectors` a son propre sérialiseur.

Les vecteurs `escapes`, `unicode_raw`, `no_html_escape`, `empty_content_no_tags` et `tags_escaped` couvrent ces règles.

### Signature reproductible

Les vecteurs sont signés avec `aux_rand` = 32 octets nuls (BIP-340). En production, `core` utilise un `aux_rand` **aléatoire**. La valeur fixe ne sert qu'aux tests, pour que Rust (`sign_schnorr_with_aux_rand`) et Go (`schnorr.Sign` + `CustomNonce`) obtiennent les mêmes octets.

## 2. Version du protocole

- Tout événement produit par ChatON porte le tag `["v","0"]`.
- **Exceptions** : le sceau (13) et l'emballage (1059, et sa variante éphémère 21059). NIP-59 impose des tags vides sur le sceau et seulement `p` sur l'emballage, et un tag en plus révélerait le client utilisé. Seule exception : `expiration` (NIP-40) sur l'emballage d'un message éphémère (§ 5). La version est portée par le message intérieur (14).
- Un événement **sans** tag `v` est traité comme v0, pour accepter les autres clients Nostr.
- Un `v` inconnu : l'UI ne l'affiche pas, mais les relais le stockent et le relaient quand même.

## 3. Kinds utilisés en v0

**Nom affiché** : `display_name` du profil (kind 0), libre et non unique. Le client le ramène à une ligne de 32 caractères au plus, sans caractères de contrôle ni de direction (bidi), et ne l'affiche **jamais** sans le handle vérifié (ou l'npub) à côté : c'est le handle qui identifie. Il suit la clé, donc il survit à une migration ; la photo, hébergée par l'ancienne instance, non.

**Profil personnalisé** : tout est public, comme le reste du kind 0, et le client nettoie ce qu'il lit comme ce qu'il publie.

- `about` : la bio, texte brut de 190 caractères et 6 lignes au plus, sans caractères de contrôle (hors saut de ligne) ni de direction.
- `banner` : image de bannière, aux mêmes règles que `picture` (§ 10).
- `chaton` (ajout ChatON, ignoré par les autres clients) : `{"colors": [c1, c2], "layers": [...]}`.
  - `colors` : deux couleurs `#rrggbb` qui teintent la carte de profil (c1 en haut, c2 en bas). Elles ne changent **pas** la teinte de la personne, tirée de sa clé (avatar, nom dans les messages) : choisie, elle permettrait d'imiter celle d'un autre.
  - `layers` : une image au plus, posée sur la carte, sous l'avatar et le texte (une liste, pour pouvoir en permettre plus un jour) : `{"url", "x", "y", "w", "r", "o"}`. `url` suit les règles de `picture` (§ 10). `x` et `y` placent le centre de l'image, `w` sa largeur, en fractions de la largeur de la carte (`x` de 0 à 1, `y` de 0 à 2, `w` de 0,05 à 1,5). `r` est la rotation en degrés (−180 à 180), `o` l'opacité (0,1 à 1). Hors bornes, une valeur est ramenée dans les bornes ; un calque invalide est ignoré.
- La carte a une bannière de proportions 8:3. Les calques passent au-dessus de la bannière et de l'avatar, **jamais** au-dessus du texte : une image ne peut pas cacher le handle ni en dessiner un faux par-dessus.

| Kind | Usage | NIP | Signé ? | Étape |
|---|---|---|---|---|
| 0 | Profil (`name`, `display_name`, `picture`, `nip05`, `about`, `banner`, `chaton`) | 01, 24 | oui | 4 |
| 10002 | Liste de relais (outbox) | 65 | oui | 4 |
| 10050 | Relais préférés pour les MP | 17 | oui | 4 |
| 14 | Message privé (« rumeur »), y compris l'invitation à un appel (`call`, `call-end`, § 11) | 17 | **non** | 4, 9 |
| 15 | Fichier en message privé (« rumeur », § 10) | 17 | **non** | 6b |
| 13 | Sceau (contenu chiffré NIP-44) | 59 | oui | 4 |
| 1059 | Emballage (clé jetable) | 59 | oui | 4 |
| 22242 | Authentification au relais | 42 | oui | 3 |
| 27235 | Authentification HTTP (annuaire, push, jetons de voix) | 98 | oui | 3 |
| **24135** | **Liaison d'appareils** (éphémère, propre à ChatON, § 8) | — | oui (clé jetable) | 5 |
| **24136** | **Présence** (éphémère, propre à ChatON, § 12) | — | oui (clé de présence, ou l'auteur dans une communauté) | 12 |
| **24137** | **Saisie** (« en train d'écrire », éphémère, propre à ChatON) : dans un salon (§ 9), ou rumeur dans un `21059` (§ 5) | — | oui (l'auteur), **non** en rumeur | 14 |
| 21059 | Emballage **éphémère** (jamais stocké) d'une saisie en MP (§ 5) | 59 | oui (clé jetable) | 14 |
| 30078 | Réglage de présence synchronisé entre mes appareils (`d` = `chaton/presence`, chiffré pour moi, § 12) | 78 | oui | 12 |
| 9 | Message dans un salon (`h` = salon), réponse (`q`, NIP-C7), mentions (`p`, `mention`) | 29, C7 | oui | 6, 12 |
| 7 | Réaction à un message de salon (§ 9, « Messages ») | 25 | oui | 12 |
| 9000, 9001, 9002, 9005, 9007, 9008, 9009 | Modération : rôles, retrait, métadonnées, suppression, création, invitation (§ 9) | 29 | oui | 6 |
| 9021, 9022 | Demande pour rejoindre, quitter | 29 | oui | 6 |
| 39000–39003 | État d'un groupe : métadonnées (dont `owner`), rôles des membres, membres, définition des rôles (§ 9). **Signés par le relais** | 29 | oui (relais) | 6, 12 |
| 39004 | Participants d'un salon vocal (`participant`, § 11). **Signé par le relais** | 29 | oui (relais) | 9 |
| **9010** | **Épingles d'un salon** : la liste entière (propre à ChatON, § 9, « Messages ») | — | oui | 12 |
| 1018 | Vote à un sondage, dans un `9011` (§ 9, « Messages ») | 88 | oui | 14 |
| 31925 | Réponse à un événement, dans un `9011` (§ 9, « Messages ») | 52 | oui | 14 |
| 1984 | Signalement d'un message à la modération (« rumeur » dans un gift wrap, § 9, « Modération ») | 56 | **non** | 14 |
| **39005** | **Messages épinglés d'un salon** (propre à ChatON). **Signé par le relais**. Plus publié depuis l'étape 13c (§ 13) | — | oui (relais) | 12 |
| 10009 | Mes communautés (`group`) | 51 | oui | 6 |
| **9011**, **9012**, **9013** | **Communauté chiffrée** : message, changement et état d'un groupe MLS (§ 13) ; aussi pour les salons de MP (§ 15) | — | oui | 13 |
| **9014** | **Salon de MP en MLS** : ses membres, signé par son propriétaire (§ 15) | — | oui | 13h |
| 30443 | KeyPackage MLS d'un appareil (§ 15), comme Marmot | — | oui | 13h |
| 444 | Welcome MLS d'un salon de MP (« rumeur » dans un gift wrap, § 15), comme Marmot | 59 | **non** | 13h |
| **9015** | **Réveil** d'un membre d'un salon de MP, pour sa notification push (« rumeur » dans un gift wrap, § 15) | 59 | **non** | 13h |
| **9016** | **Retrait** d'un membre d'un salon de MP, par son propriétaire (« rumeur » dans un gift wrap, § 15) | 59 | **non** | 13j |
| **9017** | **Accusé de lecture** en MP, optionnel (« rumeur » dans un gift wrap, § 5) | 59 | **non** | 14 |
| **9018** | **Délai des messages éphémères** d'une conversation privée (« rumeur », comme un 14, § 5) | 59 | **non** | 14 |
| 10000 | Mes blocages (sourdine) : clés et instances, **contenu privé** chiffré pour moi (§ 5) | 51 | oui | 10 |
| 24242 | Autorisation Blossom (envoi d'un fichier, § 10) | Blossom BUD-01 | oui | 6b |

**Kinds propres à ChatON** : autorisés seulement quand aucune NIP ne convient (aujourd'hui, la liaison d'appareils et les épingles de salon : NIP-29 n'en a pas, et la liste NIP-51 `10001` est personnelle ; les groupes MLS, § 13 : Marmot signe ses messages avec une clé jetable, ce qui empêcherait le relais de modérer). Ils sont **documentés ici avant tout code**, avec un vecteur. Les autres clients Nostr les ignorent.

## 4. NIP prises en charge

| NIP | Rôle | Étape |
|---|---|---|
| 01 | Événements, signature, protocole relais | 1 |
| 05 | `pseudo@instance` → clé publique | 3 |
| 11 | Document d'information du relais | 3 |
| 42 | Authentification au relais | 3 |
| 98 | Authentification HTTP | 3 |
| 17, 44, 59 | Messages privés chiffrés | 4 |
| 19 | Encodages `npub`, `nprofile`… (affichage seulement) | 4 |
| 65 | Liste de relais | 4 |
| 24 | Champs de profil en plus : `banner` (§ 3) | — |
| 49 | Clé privée chiffrée par mot de passe : export `ncryptsec` (scrypt log_n 16, mot de passe de 8 caractères au moins), accepté à l'import | — |
| 29 | Communautés et salons (§ 9) | 6 |
| 51 | Listes : mes communautés (`10009`), mes blocages (`10000`) | 6, 10 |
| 09, 25 | Suppression d'un message privé, réactions | plus tard |
| 92 | Pièce jointe dans un message (`imeta`, § 10) | 6b |
| Blossom (BUD-01, 02) | Fichiers et médias (§ 10) | 6b |
| 29 (salons « livekit ») | Salons vocaux et leurs participants (§ 11) | 9 |
| 78 | Données d'application : mon statut de présence, pour mes appareils (§ 12) | 12 |
| 40 | Expiration : messages éphémères (§ 5). Le relais refuse un événement déjà expiré, ne le sert plus, et l'efface (au plus une heure plus tard) | 14 |

Rejetées : **04** (ancien format de MP, qui fuit les métadonnées : remplacé par 17), **28** et **72** (remplacées par 29), **07** (les clés vivent dans `core`, pas dans une extension de navigateur).

## 5. Messages privés (NIP-17)

```
1059 emballage   signé par une clé jetable, chiffré clé jetable ↔ destinataire
 └─ 13 sceau     signé par l'auteur, chiffré auteur ↔ destinataire
     └─ 14 message   NON signé
```

- Chiffrement **NIP-44 v2** uniquement, fait **exclusivement dans `core`**. `core` s'appuie sur `rust-nostr`, dont la suite de tests passe déjà les vecteurs officiels de NIP-44 (`nip44.vectors.json`). `core` teste l'aller-retour complet d'un MP et le rejet d'un sceau falsifié (`core/src/dm.rs`).
- Le serveur ne voit que l'emballage : le destinataire (`p`), une clé d'expéditeur jetable, un horodatage légèrement aléatoire et un contenu chiffré.

### Groupes

Une conversation de groupe est un MP NIP-17 à plusieurs destinataires, comme les groupes de MP de Discord. Les MP en MLS (§ 15) les remplacent entre clients qui le permettent.

- **Salon** : l'ensemble {auteur} ∪ les `p` d'un kind 14 ou 15. On l'identifie par la liste triée des clés de ses membres, la même pour tous. Un MP à deux est le salon [moi, lui].
- **Taille** : **10 membres au plus**, auteur compris. `core` refuse d'envoyer au-delà et ignore un message reçu pour un salon plus grand.
- **Envoi** : un emballage par membre, vers ses relais, plus un vers moi pour mes autres appareils. La rumeur, donc son id, est la même pour tous.
- **Nom** : tag `subject` de NIP-17, 100 caractères au plus. Le dernier `subject` vu dans le salon l'emporte. Nommer ou renommer envoie un kind 14 au contenu vide avec un `subject` (vecteur `group_dm_rumor`). Créer un groupe exige un nom et envoie cet événement, pour que les membres voient le groupe tout de suite. Un contenu vide n'est accepté qu'avec un `subject` ou un fichier.
- **Membres** : la liste ne change jamais. Ajouter quelqu'un crée un nouveau salon, à l'historique vide. Personne ne peut être retiré.
- Le coût grandit avec le nombre de membres (un emballage chacun), d'où la limite.

### Modifier un message

Une rumeur 14 qui porte `["edit", <id>]` (vecteur `dm_edit_rumor`) remplace le texte du message `id`, un 14 du même salon et du même auteur, avec du texte (ni un simple `subject`, ni un appel, ni un fichier). Mêmes règles qu'en communauté (§ 9, « Modification ») : la plus récente l'emporte, le message est marqué « modifié », une modification n'est ni un nouveau message ni une cible. Elle passe comme tout message : NIP-17 ou salon MLS (§ 15).

### Répondre, réagir, supprimer

Comme en communauté (§ 9, « Messages »), dans une rumeur qui passe comme tout message : gift wraps `1059` stockés et copie pour mes appareils, ou salon MLS (§ 15).

- **Réponse** : une rumeur 14 ou 15 qui porte `["e", <id du parent>]` (NIP-17 ; vecteur `dm_reply_rumor`) répond au message `id`, un 14 ou 15 du même salon. Le client affiche un extrait du parent ; un parent supprimé s'affiche « message supprimé », un parent inconnu ou expiré n'affiche rien.
- **Réaction** : une rumeur `7` (les `p` du salon, comme un 14 ; `["e", <id du message>]`, `["k", "14"]` ; l'emoji dans le contenu, 64 octets au plus ; vecteur `dm_reaction_rumor`). Le message visé est un 14 ou 15 du même salon ; une même clé ne met pas deux fois le même emoji sur un message. Le client compte les réactions par emoji ; une réaction n'est ni un nouveau message ni une notification.
- **Suppression** : une rumeur `5` (les `p` du salon ; `["e", <id>]` ; contenu vide ; vecteur `dm_delete_rumor`) retire mon message ou ma réaction `id`, du même salon et du même auteur. Le client ne l'affiche plus, ni ses modifications, ni ses réactions. Retirer une réaction, c'est la supprimer. Une suppression ne porte jamais d'`expiration` : elle ne doit pas disparaître avant ce qu'elle vise.
- **Ce que la suppression ne protège pas** : comme un message éphémère, un membre a pu le lire ou le copier, et un autre client peut l'ignorer. Les emballages restent sur les relais, chiffrés.

### Aperçu de lien

Une rumeur 14 peut porter le même `["preview", <url>, <titre>, <description>]` qu'un message de salon (§ 9, « Aperçu de lien »), aux mêmes règles.

### En train d'écrire

- Une rumeur `24137` (les `p` du salon, comme un 14 ; contenu vide ; vecteur `dm_typing_rumor`), scellée comme un MP (sceau 13 signé par l'auteur), dans un **gift wrap éphémère `21059`** (NIP-59 : mêmes règles qu'un `1059`, mais le relais ne le stocke jamais). Un par autre membre, vers ses relais de MP ; pas de copie pour mes appareils. Même chemin pour un salon MLS (§ 15).
- Le relais l'accepte et le sert comme un `1059` : pour un utilisateur local, seulement à lui, authentifié. Il ne compte pas dans la limite de gift wraps par destinataire (§ 6 de `federation.md`), seulement dans celle par IP.
- Le client n'en envoie que dans une conversation où il a déjà écrit (jamais à une demande), de 10 membres au plus, au plus un toutes les **5 s** pendant qu'on écrit. Il ignore une saisie d'une conversation inconnue ou d'une personne bloquée, et affiche « X écrit… » **7 s** après la dernière, ou jusqu'au prochain message de X.

### Accusés de lecture

- **Optionnels**, coupés par défaut : le réglage `receipts` (booléen, absent = coupé) est dans mon `30078` `chaton/presence` (§ 12), partagé par mes appareils. **Réciproques** : coupés, le client n'en envoie pas et n'affiche pas ceux des autres.
- Une rumeur `9017` (les `p` du salon, comme un 14 ; `["e", <id>]` du dernier message lu ; contenu vide ; vecteur `dm_read_rumor`), scellée comme un MP, dans un gift wrap `1059` **stocké**, pour que l'autre la voie en revenant. Un par autre membre, vers ses relais de MP ; pas de copie pour mes appareils. Même chemin pour un salon MLS (§ 15).
- Le client en envoie un quand il affiche un message plus récent d'un autre membre, dans une conversation de 10 membres au plus où il a déjà écrit (jamais à une demande). Il garde le plus récent de chaque membre, et affiche « Lu » sous mon dernier message que tous les autres ont lu (lu : ce message ou un plus récent).
- Coût : un gift wrap par autre membre à chaque lecture, d'où la limite.

### Messages éphémères

Une conversation privée peut effacer ses messages après un délai, comme Signal. N'importe quel membre le règle, pour tous.

- **Régler** : une rumeur `9018` (les `p` du salon, comme un 14 ; `["ttl", <secondes>]`, `"0"` pour désactiver ; contenu vide ; vecteur `dm_timer_rumor`), envoyée comme un message : gift wraps `1059` stockés et copie pour mes appareils, ou dans le salon MLS (§ 15). Elle reste dans l'historique, où le client affiche « X a réglé les messages éphémères sur 1 jour ». Délai de 0 à 31 jours (2 678 400 s) ; au-delà, la rumeur est ignorée.
- **Délai en cours** : celui du `9018` le plus récent du salon. Sans `9018`, aucun.
- **Envoyer** : tant qu'un délai `d` est en cours, mes messages (14 et 15, modifications comprises) portent `["expiration", created_at + d]` (NIP-40) dans la rumeur (vecteur `dm_expiring_rumor`). Chaque emballage `1059` porte aussi `["expiration", …]`, ancré sur son `created_at` décalé (NIP-59) : `created_at + d + 2 jours`, pour qu'il ne parte jamais déjà expiré sans dévoiler l'heure d'envoi. Le relais l'efface donc entre `d` et `d + 2 jours` après l'envoi. Un nom de groupe (`subject`) et une invitation à un appel n'expirent pas.
- **Recevoir** : le client n'affiche plus un message dont l'`expiration` de la rumeur est passée, et l'efface de sa base locale (emballage, ou rumeur gardée d'un salon MLS). Il le fait aussi pour un message reçu d'un autre client, quel que soit le délai en cours.
- **Ce que ça ne protège pas** : un membre peut copier ou photographier un message avant qu'il disparaisse, ou utiliser un client qui ignore l'`expiration`. Le relais voit qu'un emballage expire, et à peu près quand. Les fichiers envoyés restent sur le serveur Blossom de leur auteur (chiffrés, leur clé disparaît avec le message).

### Qui écrit : le tag `nip05`

Une rumeur 14 ou 15 envoyée par ChatON porte `["nip05", "pseudo@instance"]`, le handle de son auteur (vecteur `dm_rumor_nip05`). Il est authentifié par le sceau, comme le reste de la rumeur, mais le destinataire ne le croit qu'après vérification NIP-05 : `pseudo@instance` doit donner la clé du sceau. Une fois vérifié, il donne l'**instance** de l'expéditeur (pour les règles et les blocages, ci-dessous) et ses relais (pour répondre, `federation.md` § 3). Absent ou faux, il est ignoré : l'expéditeur n'a pas d'instance connue. Les autres clients NIP-17 l'ignorent.

### Demandes et blocages

- **Demande** : une conversation où je n'ai jamais écrit. Elle est rangée à part, ne notifie pas, et ses appels ne sonnent pas. Y répondre l'accepte. Rien n'est stocké : mes messages envoyés sont synchronisés entre mes appareils, donc tous sont d'accord.
- **Mes blocages** : un `10000` (NIP-51) dont tout le contenu est **privé**, une liste de tags chiffrée en NIP-44 pour moi-même (vecteur `mute_list`, contenu opaque) : `["p", <clé>]` pour une personne, `["instance", <domaine>]` pour toute une instance. Personne d'autre ne sait qui je bloque.
- **À la réception**, le client écarte (ni gardé, ni notifié, ni affiché) un MP dont la clé est bloquée par moi, dont l'instance vérifiée est bloquée par moi, ou que les règles de mon instance refusent (`federation.md` § 6). Dans une communauté, les messages d'une clé que je bloque sont masqués.

### Pourquoi le message (14) n'est pas signé

Le sceau, signé par l'auteur, prouve au destinataire qui a écrit. Le message intérieur n'a pas de signature, donc **le message seul ne prouve rien** : une copie du texte déchiffré, une capture ou une base locale volée sans les sceaux ne peut pas être attribuée à l'auteur.

**Ce n'est qu'un déni partiel, pas celui de Signal.** Un destinataire qui conserve le sceau et révèle la clé de conversation NIP-44 peut prouver à un tiers que l'auteur a bien envoyé ce contenu. Le sceau signé couvre le texte chiffré, et le MAC empêche de le faire déchiffrer en autre chose. Pour un déni complet, il faudrait des clés éphémères (type Signal ou MLS) : MLS est reporté (voir ci-dessous).

Conséquence : un kind 14 (ou 15) **portant une `sig` est rejeté** (vecteur `signed_rumor`), car une rumeur signée serait une preuve autonome.

### Limite connue : pas de confidentialité persistante

NIP-17/44 utilisent les clés à long terme. **Si une clé privée fuit, tous les MP et groupes passés stockés par les relais deviennent déchiffrables.** On l'accepte pour la v0.

MLS (via Marmot) apporterait la confidentialité persistante et des membres modifiables. Marmot est **écarté** (2026-11-15) : la crate publiée `mdk-core` 0.8 dépend de nostr 0.44 et d'openmls 0.8.1, dont les correctifs de sécurité sont postérieurs, et la version courante de MDK n'est pas publiée et son spec reste un brouillon. ChatON fait ses MP en MLS à sa façon, avec openmls comme pour les communautés (§ 15, étape 13h) ; il reprend de Marmot les kinds `30443` et `444`.

## 6. Validation à la réception

Dans cet ordre, et tout échec rejette l'événement :

1. JSON bien formé, champs aux bons types, hexadécimal en minuscules et de la bonne longueur.
2. `kind` 14 ou 15 et `sig` présente → rejet (`signed_rumor`).
3. `id` recalculé ≠ `id` reçu → rejet (`bad_id`).
4. Signature invalide pour `pubkey` → rejet (`bad_sig`). Ne s'applique pas à un kind 14 ou 15, qui n'est validé qu'à l'intérieur d'un sceau valide.
5. `created_at` plus de **15 minutes** dans le futur → rejet. Constante à ajuster.

Pour un kind 14 ou 15 extrait d'un sceau : son `pubkey` doit être **égal** à celui du sceau, sinon c'est une usurpation et le message est rejeté.

## 7. Régénérer les vecteurs

```bash
cd server && go run ./cmd/genvectors > ../spec/test-vectors/events.json
go test ./cmd/genvectors/   # vérifie le fichier commité et le vecteur officiel BIP-340 n°0
```

Ajouter un kind = ajouter un cas dans `server/cmd/genvectors/main.go`, régénérer, commiter le JSON.

## 8. Liaison d'appareils (kind 24135)

Il n'y a **pas de coffre** : le serveur ne détient jamais la clé privée, même chiffrée (voir `CLAUDE.md`, décisions). Un nouvel appareil **B** reçoit la clé d'un appareil **A** déjà connecté, à travers le relais, protégée par un code court et un PAKE. Aucune NIP ne couvre ce besoin, d'où un kind propre à ChatON.

### Le code

- 10 caractères en base32 de Crockford (`0123456789ABCDEFGHJKMNPQRSTVWXYZ`), affichés `XXXX-XXX-XXX`. Les 4 premiers forment le **canal** (20 bits), les 6 derniers le **secret** (30 bits).
- Saisie tolérante : majuscules, tirets et espaces ignorés, `I`/`L` → `1`, `O` → `0`.
- Généré par A, valable **5 minutes** et pour **une seule tentative** : après un échange PAKE, réussi ou non, il est brûlé.

### Échange

Tous les messages sont des événements **éphémères** de kind `24135` (le relais ne les stocke pas), signés par une **clé jetable** propre à chaque côté, avec les tags `["v","0"]` et `["c", <canal>]`, où `<canal> = hex(sha256("chaton-link-v0|" + handle + "|" + canal du code))`. Le contenu est un objet JSON `{"type": …}`.

| # | De | `type` | Champ | Contenu |
|---|---|---|---|---|
| 1 | B | `pake` | `msg` | message SPAKE2 de B, base64 |
| 2 | A | `pake` | `msg` | message SPAKE2 de A, base64 |
| 3 | B | `hello` | `data` | nom de l'appareil, chiffré avec `K` |
| 4 | A | `key` | `data` | clé privée (`nsec`), chiffrée avec `K`, après confirmation de l'utilisateur sur A |
| 4 | A | `refused` | — | l'utilisateur a refusé |
| 4 | A | `failed` | — | `hello` indéchiffrable : mauvais code |
| 5 | B | `done` | `data` | `"ok"`, chiffré avec `K` |
| 6 | A | `history` | `data` (facultatif) | où trouver l'historique (ci-dessous), en JSON chiffré avec `K` ; absent s'il n'y a rien |

- **SPAKE2** sur Ed25519 (crate RustCrypto `spake2`) : mot de passe = le secret du code (6 caractères), identités `"chaton-link-v0|A|" + handle` et `"chaton-link-v0|B|" + handle`. La sortie (32 octets) est la clé `K`.
- **Chiffrement** : NIP-44 v2, avec `K` utilisée directement comme clé de conversation.
- **Ordre** : un événement éphémère n'est livré qu'aux abonnés présents. A s'abonne au canal dès qu'il affiche le code ; B s'abonne **avant** de publier, puis parle en premier. A répond au premier message sans action de l'utilisateur : si B n'a pas de réponse en 10 secondes, aucun appareil n'affiche ce code (expiré ou faux). L'abonnement de B compte comme un auditeur, le relais ne signale donc pas de diffusion « dans le vide ».
- A n'accepte que la **première** clé jetable de B qui se présente ; chaque côté ignore ses propres événements.
- B vérifie que la clé reçue correspond à la clé publique que l'annuaire associe au handle (NIP-05) avant de l'enregistrer.
- Avec la clé, B déchiffre la partie privée de ma `10009`, qui porte mes communautés et leurs clés de métadonnées (§ 13).

### Historique des MP

B ne peut pas déchiffrer les messages MLS d'avant son entrée (§ 15) : A lui passe ceux qu'il a ouverts.

- Après le `done`, A met ses rumeurs gardées (`4444`) et ses marqueurs de salons finis (`4445`), en un tableau JSON d'événements, dans un fichier chiffré comme une pièce jointe (§ 10 : AES-256-GCM, clé neuve), déposé sur le Blossom de son instance. Les marqueurs d'abord, puis les messages du plus récent au plus ancien, jusqu'à 25 Mo.
- Le `history` porte `{"url", "sha256", "plain_sha256", "key", "nonce"}` (les champs d'une pièce jointe). La clé du fichier ne passe que sous `K` : ni le relais ni qui volerait plus tard le `nsec` ne la retrouve.
- B attend le `history` 60 secondes au plus (un A d'avant ne l'envoie pas). Il ne télécharge que sur l'instance de son compte, vérifie les empreintes, garde les événements signés par sa clé et de kind `4444` ou `4445`, puis supprime le fichier (BUD-02). L'historique est un plus : s'il échoue, la liaison reste faite.
- Les communautés ne sont pas concernées : un nouvel appareil y lit ce qui suit son entrée (`security.md`).

### Ce que ça protège

- Le relais (et quiconque enregistre le trafic) ne voit que des messages SPAKE2 et des données chiffrées. Il **ne peut pas tester des codes hors ligne** : un mauvais code ne donne qu'une tentative en ligne, et le code est ensuite brûlé.
- Un code volé (par-dessus l'épaule) ne suffit pas : **A demande confirmation** en affichant le nom de l'appareil qui se lie.
- Limite : si toutes les sessions d'un utilisateur sont perdues sans **export de la clé**, le compte est perdu. L'interface pousse cet export juste après l'inscription. L'export est en clair (`nsec`) ou chiffré par un mot de passe (NIP-49, `ncryptsec`) ; l'import accepte les deux.

## 9. Communautés (NIP-29)

Une **communauté** (un « serveur » façon Discord) est un groupe NIP-29 hébergé par le relais d'une instance. Ses **salons** sont des sous-groupes : chacun porte `parent` = la communauté, et la communauté liste ses salons dans l'ordre (`child`). Le relais applique les permissions et publie l'état de chaque groupe, signé avec **sa propre clé** (NIP-11 `self`).

### Identifiants et état

- Identifiant d'un groupe : 12 caractères `[a-z0-9]`, tirés au hasard par le client qui le crée. Adresse NIP-29 : `<hôte>'<id>`.
- Une communauté ChatON est toujours `private` (seuls les membres lisent), `closed` (on entre avec un code d'invitation) et `restricted` (seuls les membres écrivent). Le relais impose ces trois drapeaux, quoi que dise un `9002`.
- Les membres et les rôles sont ceux de la **communauté** ; ses salons en héritent.
- L'état publié par le relais : `39000` (`d`, `name`, `picture`, `about`, `banner`, drapeaux ; pour une communauté `owner`, `category` et `child` ; pour un salon `parent`, `slowmode`, `user_limit`), `39001` (`p` + identifiants de rôles), `39002` (`p` des membres, puis `["timeout", <clé>, <unix>]` des exclusions temporaires en cours), `39003` (les rôles, ci-dessous). Un client n'accepte ces événements que signés par la clé `self` du relais qui héberge le groupe.

### Rôles et permissions

Les permissions sont des **noms**. Un nom inconnu est ignoré (un client plus ancien ne casse pas).

| Permission | Portée | Ce qu'elle permet |
|---|---|---|
| `administrator` | communauté | tout, sauf ce qui est réservé au propriétaire |
| `manage_community` | communauté | nom, image, description, bannière |
| `manage_channels` | salon | créer, renommer, ordonner, supprimer des salons et catégories |
| `manage_roles` | salon | définir les rôles, les donner ; permissions des salons |
| `manage_invites` | communauté | voir et révoquer toutes les invitations |
| `create_invite` | communauté | créer une invitation |
| `kick_members` | communauté | retirer un membre (`9001`) |
| `ban_members` | communauté | bannir, débannir |
| `moderate_members` | communauté | exclure temporairement |
| `view_audit_log` | communauté | lire le journal de modération |
| `manage_messages` | salon | supprimer les messages des autres, épingler |
| `mention_everyone` | salon | mentionner `@everyone` et les rôles non mentionnables |
| `view_channel` | salon | voir le salon et son historique |
| `send_messages` | salon | écrire (`9`) |
| `attach_files` | salon | joindre des fichiers |
| `add_reactions` | salon | réagir |
| `connect` | salon | rejoindre un salon vocal |
| `speak` | salon | parler en vocal |
| `stream` | salon | partager son écran |
| `mute_members` | salon | couper le micro ou le son d'un autre en vocal |
| `move_members` | salon | déplacer ou déconnecter un autre en vocal |

**Définition des rôles** : dans `39003`, un tag par rôle, **du plus haut au plus bas** (l'ordre est la hiérarchie) :

```
["role", <id>, <nom affiché>, <couleur #rrggbb ou "">, <attribut>…]
["role", "everyone", "@everyone", "", <permission>…]     ← toujours présent, toujours en dernier
```

- `<id>` : `[a-z0-9]{1,16}`, stable (renommer un rôle ne change pas les membres). `everyone` est réservé : c'est la base de tous les membres, il ne se donne pas.
- Un attribut est une permission, `hoist` (afficher ses membres à part) ou `mentionable` (tout le monde peut le mentionner).
- Un client NIP-29 tiers lit ces tags comme `["role", nom, description]` : il voit l'identifiant et le nom affiché.
- Les rôles d'un membre restent dans `39001` : `["p", <clé>, <id>…]`.
- **Propriétaire** : `["owner", <clé>]` dans le `39000` de la communauté. C'est son créateur ; pour une communauté créée avant ce format, l'auteur de son `9007`. Il a toutes les permissions, ne peut ni partir, ni être retiré, et lui seul supprime la communauté.

**Rôles par défaut** (une nouvelle communauté, et une communauté d'avant ce format au chargement) :

| id | Nom | Attributs |
|---|---|---|
| `admin` | Admin | `hoist administrator` |
| `moderator` | Modérateur | `hoist manage_messages kick_members ban_members moderate_members create_invite view_audit_log mute_members move_members` |
| `everyone` | @everyone | `view_channel send_messages attach_files add_reactions connect speak stream` |

**Permissions effectives** d'un membre, dans la communauté ou dans un salon (vecteurs : `spec/test-vectors/permissions.json`, que Rust et Go doivent reproduire) :

1. Le propriétaire a **toutes** les permissions (on s'arrête là).
2. Base = les permissions de `everyone` ∪ celles de ses rôles. Si la base contient `administrator` : toutes les permissions (on s'arrête là : surcharges et exclusion temporaire ne s'appliquent pas).
3. Dans un salon, les surcharges du salon (`["allow" | "deny", <cible>, <permission>…]`, cible = un id de rôle, `everyone` ou une clé) s'appliquent dans cet ordre : `everyone` (retirer `deny`, ajouter `allow`), puis l'union des `deny` de ses rôles retirée et l'union de leurs `allow` ajoutée, puis la surcharge de sa clé.
4. Dans un salon : sans `view_channel`, aucune permission ; sans `connect`, ni `speak` ni `stream`.
5. Partout, exclu temporairement (`["timeout", <clé>, <unix>]` dans `39002`, non échu) : seulement `view_channel`.

Seuls les noms de la table ci-dessus sortent du calcul : `hoist`, `mentionable` et les noms inconnus n'en font pas partie.

**Hiérarchie** : le rang d'un membre est la position de son rôle le plus haut (`everyone` est le plus bas) ; le propriétaire est au-dessus de tous. Un membre ne retire, ne bannit, n'exclut et ne change les rôles que de membres de rang **strictement inférieur**, et ne donne ou ne retire que des rôles strictement sous le sien. `administrator` ne passe pas outre la hiérarchie.

**Qui fait quoi** :

| Action | Permission |
|---|---|
| Écrire un message (`9`) | `send_messages` dans un salon texte, au rythme du mode lent |
| Supprimer un message (`9005`) | le sien, ou `manage_messages` dans le salon |
| Réagir (`7`) | `add_reactions` dans le salon |
| Retirer une réaction (`9005`) | la sienne, ou `manage_messages` dans le salon |
| Épingler, désépingler (`9010`) | `manage_messages` dans le salon |
| Créer une invitation (`9009`) | `create_invite` |
| Retirer un membre (`9001`) | `kick_members`, et la cible plus bas que soi |
| Bannir (`9001` + `ban`), débannir (`9005` du ban) | `ban_members`, et la cible plus bas que soi (pour bannir) |
| Exclure temporairement (`9000` + `timeout`) | `moderate_members`, et la cible plus bas que soi |
| Donner des rôles (`9000`) | `manage_roles`, rôles et cible plus bas que soi |
| Modifier nom, image, description, bannière (`9002`) | `manage_community` |
| Réordonner les salons, gérer les catégories (`9002`) | `manage_channels` |
| Modifier les rôles (`9002`) | `manage_roles`, voir « Réglages » |
| Transférer la communauté (`9002`) | le propriétaire, à un membre |
| Créer un salon (`9007`) | `manage_channels` dans la communauté, membre de n'importe quelle instance |
| Modifier un salon (`9002`) | `manage_channels` dans ce salon |
| Supprimer un salon (`9008`) | `manage_channels` dans ce salon |
| Supprimer la communauté (`9008`) | le propriétaire |
| Quitter (`9022`) | tout membre sauf le propriétaire |

### Lecture

Pour lire les événements d'une communauté, il faut s'être authentifié (NIP-42) avec la clé d'un membre : une requête qui vise par `#h` une communauté (ou l'un de ses salons) dont on n'est pas membre est refusée en entier. Ensuite, le relais **retire des résultats**, stockés comme en direct, ce que cette clé n'a pas le droit de lire :

| Événements | Lisibles avec |
|---|---|
| messages (`9`), réactions (`7`), leurs suppressions (`9005`) | `view_channel` dans leur salon |
| débannissements (`9005` `["k", "9001"]`) | `view_audit_log` |
| invitations (`9009`), entrées (`9021`), révocations (`9005` `["k", "9009"]`) | `view_audit_log` ou `manage_invites` |
| autres demandes (`9000`, `9001`, `9002`, `9007`, `9008`, `9022`) | `view_audit_log` |

On lit toujours ses propres événements. L'état signé par le relais (`39000`–`39005`) reste lisible par tous, sauf celui d'un salon privé (« Salons privés »).

### Créer une communauté et ses salons

1. `9007` `["h", C]` : seule une clé qui a un handle sur l'instance peut créer une communauté. Le relais en fait le propriétaire (`owner`) et l'`admin`, en publiant lui-même un `9000` `["h", C], ["p", créateur, "admin"]`, et la dote des rôles par défaut.
2. `9002` `["h", C], ["name", …]`, avec le propriétaire et les rôles que le relais vient de publier (« Réglages »).
3. Pour chaque salon : un `9007` (« Salons et catégories »).

Un `9002` remplace **toutes** les métadonnées du groupe (NIP-29) : le client renvoie toujours chaque tag.

### Salons et catégories

**Créer un salon** : un seul événement, `9007` `["h", S], ["parent", C], ["name", <nom>]`, plus `["livekit"]` pour un salon vocal, `["forum"]` pour un forum (vecteur `channel_create_forum` ; pas les deux) et `["category", <id>]` pour le ranger (vecteur `channel_create`). S est un nouvel identifiant (§ 9, identifiants). L'auteur doit avoir `manage_channels` dans C, quelle que soit son instance. Le relais crée le salon et l'ajoute **lui-même** à la fin de C (ou de sa catégorie), puis publie le `39000` de S et celui de C. Deux salons créés en même temps restent donc listés tous les deux. Un `9007` sans `parent` crée une communauté (étape 1). Une communauté a 500 salons au plus.

**Supprimer un salon** : `9008` `["h", S]`. Le relais le retire de C.

**Ranger** : dans le `9002` et le `39000` de la communauté, les catégories et l'ordre des salons :

```
["category", <id>, <nom>]          ← une par catégorie, dans l'ordre d'affichage
["child", <salon>, <id de catégorie>?]   ← dans l'ordre, sans catégorie : au-dessus des catégories
```

- `<id>` de catégorie : `[a-z0-9_-]{1,32}`, unique, stable ; nom de 1 à 100 octets (260 une fois chiffré, § 13) ; 50 catégories au plus. Un `child` ne peut nommer qu'une catégorie déclarée dans le même événement.
- Les salons d'une communauté ne s'ajoutent et ne se retirent que par `9007` et `9008`. Dans un `9002`, le relais **ignore** un `child` qu'il ne connaît pas et **ajoute à la fin** les salons qui manquent, sans catégorie : un client qui n'a pas encore vu un salon tout juste créé ne l'efface pas.
- Changer l'ordre, les catégories ou le rangement exige `manage_channels` (« Qui fait quoi »).
- Un client NIP-29 tiers lit `child` comme avant et ignore `category`.

**Réglages d'un salon** : son `9002` porte `name` (1 à 100 octets), `about` (le sujet, 1024 octets au plus ; une fois chiffrés, § 13 : 260 et 1456), `parent`, `livekit` et `forum` inchangés depuis la création, et :

- `["slowmode", <s>]` : un membre attend `s` secondes (0 à 21600) entre deux messages dans ce salon, sauf s'il a `manage_messages` ou `manage_channels`. Le relais compte depuis le moment où il a **accepté** le message précédent, en mémoire (perdu à son redémarrage). Un message trop tôt est refusé avec `slow-mode: wait <n>s`.
- `["user_limit", <n>]` : un salon vocal accueille au plus `n` personnes (1 à 99 ; absent : pas de limite).

Un salon vocal ne reçoit pas de messages (`9`), une communauté non plus : on écrit dans ses salons texte.

### Salons privés

Le `9002` et le `39000` d'un salon portent ses **surcharges** (« Permissions effectives », étape 3) :

```
["allow", <cible>, <permission>…]
["deny",  <cible>, <permission>…]      cible = un id de rôle, everyone, ou une clé (hex)
```

- Au plus un `allow` et un `deny` par cible, 100 surcharges au plus. Seules les permissions de portée « salon » y ont un sens ; une autre est refusée.
- Un salon est **privé** quand un membre sans rôle n'y a pas `view_channel` (en pratique : `["deny", "everyone", "view_channel"]`). Le propriétaire et `administrator` y voient tout.
- **Modifier les surcharges** exige `manage_roles` dans le salon. Pour chaque cible dont une surcharge change : un rôle doit être `everyone` ou strictement sous le rôle le plus haut de l'acteur, une clé celle d'un membre de rang strictement inférieur ; et chaque permission ajoutée ou retirée d'un `allow` ou d'un `deny` doit être une que l'acteur a dans ce salon. Un client renvoie les surcharges inchangées dans tout autre `9002` du salon.
- **Lecture** : l'état d'un salon privé (`39000`, `39004`), comme ses messages, n'est servi qu'à une clé authentifiée qui y a `view_channel`. Une requête non authentifiée qui le vise par `#d` est refusée (`auth-required:`). Le `39000` de la communauté liste quand même son identifiant (`child`).
- Un membre qui reçoit l'accès lit tout l'historique du salon : le client rattrape chaque salon depuis son dernier message connu **dans ce salon** (vecteur `channel_private`).

### Réglages

Un `9002` de communauté porte **tous** ses réglages : `name`, `picture`, `about`, `banner`, tous les `child`, `["owner", pk]` et tous les `role`, `everyone` en dernier. Le client relit l'état (`39000`, `39003`) juste avant de l'envoyer. Un `9002` de communauté sans `owner` ou sans rôles à ce format est **refusé** : c'est celui d'un ancien client, qui effacerait les rôles.

Le relais compare chaque réglage à l'état et exige la permission de ce qui change (« Qui fait quoi »). Pour les rôles :

- identifiant `[a-z0-9_-]{1,32}`, unique ; nom de 1 à 100 octets (260 une fois chiffré, § 13) ; couleur vide ou `#rrggbb` ; 100 rôles au plus ;
- les rôles **au-dessus de l'acteur et le sien** restent identiques et à leur place ; ceux en dessous peuvent être ajoutés, modifiés, déplacés ou supprimés ;
- un rôle ne gagne que des permissions que l'acteur a lui-même (`administrator` et le propriétaire les ont toutes).

Un rôle supprimé est retiré de ses membres (`39001`). Changer `owner` est réservé au propriétaire, et le nouveau doit être membre ; l'ancien garde ses rôles. Un `9008` de la communauté (propriétaire seulement) la vide de ses membres, supprime ses salons et invalide ses invitations.

### Règles de la communauté

Le `9002` d'une communauté peut porter `["rules", <texte>]`, chiffré avec la clé de métadonnées (§ 13) : 2000 octets au plus en clair, 2768 une fois chiffré (vecteur `group_settings_rules`). Le relais le reprend dans le `39000` ; le changer demande `manage_community`. Le client montre les règles à l'arrivée dans la communauté, puis chaque fois qu'elles changent, et n'écrit pas tant qu'elles ne sont pas acceptées sur cet appareil. Le relais ne peut pas le vérifier : c'est un rappel, pas un verrou.

### Automodération

Le `9002` d'une communauté peut porter `["automod", <liste>]`, chiffré comme les règles : un mot ou une expression par ligne, 2000 octets au plus en clair, 2768 une fois chiffré (vecteur `group_settings_automod`). Le relais le reprend dans le `39000` ; le changer demande `manage_community`. Le relais ne lit pas les salons : ce sont les clients qui appliquent la liste.

- **Correspondance** : sans tenir compte de la casse, par mots entiers. Lettres et chiffres forment les mots, tout le reste les sépare ; une ligne correspond si ses mots se suivent ainsi dans le `content` du message. Une ligne sans lettre ni chiffre ne correspond à rien.
- **Envoi** : le client n'envoie pas un `9` (message, modification, sondage, événement) dont le `content` correspond, sauf si son auteur a `manage_messages` dans le salon.
- **Réception** : le client ignore un tel `9` d'un auteur sans `manage_messages`, sauf s'il a lui-même `manage_messages` : il le garde alors, marqué, pour pouvoir agir.
- Changer la liste ne revient pas sur les messages déjà reçus. Tout membre peut lire la liste, puisque son client l'applique.

### Annuaire

Une communauté peut se montrer dans l'annuaire de son instance. Son `9002` porte alors `["directory", <nom>, <description>, <invitation>]`, **en clair** (vecteur `group_settings_directory`) : nom de 1 à 64 octets, description de 500 au plus, et le texte d'une invitation de cette communauté, sur cette instance, sans expiration ni limite d'utilisations, clé de métadonnées comprise (« Invitations », § 13). Le changer demande `manage_community`. Le relais le reprend dans le `39000`.

- Le relais sert `GET /.well-known/chaton/communities` : `[{"id", "name", "about", "members", "invite"}]`, les plus peuplées d'abord, sans celles dont l'invitation ne sert plus.
- Se montrer rend la communauté publique : qui lit l'annuaire a la clé de métadonnées, donc ses noms et réglages, et peut entrer. Ses salons restent chiffrés (MLS) pour qui n'est pas membre. Retirer le tag la retire de l'annuaire, pas la clé de ceux qui l'ont lue.
- Le client remet nom et description à jour à chaque `9002`, depuis les valeurs en clair. Pour parcourir une autre instance, il lit la même adresse sur son domaine.

### Emojis de la communauté

- Le `9002` d'une communauté porte aussi tous ses emojis : `["emoji", <nom>, <url de l'image>]` (NIP-30), 50 au plus (vecteur `group_settings_emoji`). Nom et URL sont chiffrés avec la clé de métadonnées comme les autres réglages (§ 13) : en clair, nom `[A-Za-z0-9_]{2,32}`, image sur l'instance de la communauté (§ 10), 256 Kio au plus. Le relais reprend la liste dans le `39000`. La changer demande `manage_community` ; le relais ne vérifie que le nombre et la taille chiffrée (260 et 1456 octets).
- Un message, ou une réaction, écrit `:nom:`. Le client l'affiche avec l'image si la communauté du salon a cet emoji ; sinon, le texte reste. Le client ignore un emoji au nom invalide, ou dont l'image n'est pas sur l'instance de la communauté ; pour deux emojis du même nom, le premier compte.
- Autocollant : un message fait d'un seul emoji de la communauté l'affiche en grand. Un message fait seulement d'emojis (27 au plus) les affiche plus grands que le texte. Simple règle d'affichage, le format ne change pas.

### Modération

- **Retirer** : `9001` `["h", C], ["p", clé]`, la raison (facultative, 512 octets au plus, 772 une fois chiffrée, § 13) dans `content`. La personne peut revenir avec une invitation.
- **Bannir** : le même `9001` avec `["ban"]`. La clé n'a pas besoin d'être membre (on bannit avant qu'elle n'arrive). Tant que le ban court, son `9021` est refusé (`blocked:`) (vecteur `group_ban`).
- **Débannir** : `9005` `["h", C], ["e", <id du ban>], ["k", "9001"], ["p", clé]`. Le relais lève le ban sans effacer le `9001` : l'un et l'autre restent au journal. Un ban court tant qu'aucun `9005` `["k", "9001"]` ne le vise ; le relais le recalcule au démarrage.
- **Exclure temporairement** : `9000` `["h", C], ["p", clé], ["timeout", <unix>]`, la raison dans `content`. Ce `9000` ne touche pas aux rôles (le `p` n'en porte pas). Au plus 28 jours plus tard ; `0` lève l'exclusion. Le relais la publie dans `39002`, `["timeout", clé, unix]`, tant qu'elle court (vecteur `group_timeout`). Pendant ce temps, la personne n'a que `view_channel` (« Permissions effectives », étape 5) : elle lit, mais n'écrit, ne réagit ni ne parle plus.
- **Suppressions** (`9005`) : `["k", <kind visé>]` dit ce qui est supprimé. Selon la cible :

| Cible | Qui peut |
|---|---|
| un message (`9`) | son auteur, ou `manage_messages` dans le salon |
| une réaction (`7`) | son auteur, ou `manage_messages` dans le salon |
| un ban (`9001` + `ban`) | `ban_members` ; le `9005` porte `["p", clé du banni]`, et le ban reste stocké |
| une invitation (`9009`) | son auteur, ou `manage_invites` (« Invitations ») |
| autre chose | personne : le journal ne s'efface pas |

- **Signaler** : un membre signale un message de salon par une rumeur `1984` (NIP-56) dans un gift wrap (§ 5), une par membre qui a `manage_messages` dans la communauté (propriétaire compris, sans les exceptions de salon) : `["h", C], ["e", <id du message>, <motif>], ["p", <auteur du message>], ["event", <le message>]` (vecteur `community_report_rumor`). Le motif est celui de NIP-56 : `nudity`, `malware`, `profanity`, `illegal`, `spam`, `impersonation` ou `other`. `event` porte le `9` tel que signé par son auteur (JSON NIP-01), tel qu'il est sorti du `9011` : la modération le vérifie elle-même, celui qui signale ne peut pas le falsifier, et il reste lisible si son auteur le supprime. `content` : la remarque de celui qui signale, 512 octets au plus. Le relais ne voit rien passer. À la réception, le client écarte un signalement dont le sceau n'est pas signé par l'auteur de la rumeur, qui ne vient pas d'un membre de C, ou dont le message ne vérifie pas (signature, kind `9`, `h` = un salon de C, `e` et `p` qui lui correspondent). Il les présente à ceux qui ont `manage_messages`, avec de quoi supprimer le message ou classer le signalement (classé : sur cet appareil seulement).
- **Journal** : avec `view_audit_log`, un client lit les `9000`, `9001`, `9002`, `9005`, `9007`, `9008` et `9022` de la communauté et de ses salons (« Lecture ») et les présente comme un journal. Ceux que le relais signe lui-même (un membre qui entre ou part) n'y figurent pas.

### Invitations

- Un membre qui a `create_invite` publie `9009` `["h", C], ["code", X]`, X = 8 caractères en base32 de Crockford, unique dans la communauté. En option :
  - `["expiration", <unix>]` (NIP-40) : le code ne sert plus après, et l'expiration doit être à venir ;
  - `["max_uses", n]`, 1 à 1000 : le code ne sert plus après n entrées.
  Sans eux, le code sert sans limite (vecteur `group_create_invite_limited`).
- Les utilisations se comptent sur les `9021` acceptés ; le relais les recompte au démarrage.
- **Révoquer** : `9005` `["h", C], ["e", <id du 9009>], ["k", "9009"]`, par son auteur ou avec `manage_invites`. Le relais efface le `9009` ; le code ne sert plus (vecteur `group_revoke_invite`).
- **Lister** : un client lit les `9009` et `9021` de la communauté. Avec `manage_invites` ou `view_audit_log`, il les voit tous ; sinon, seulement les siens (on lit toujours ses propres événements), sans leurs utilisations.
- Texte partagé : `<hôte>'<C>/<X>#<clé>`, par exemple `chaton.example'k3j9x2m8q0aa/AB12CD34#…` ; la clé de métadonnées (§ 13) manque pour une communauté d'avant l'étape 13e. Le relais est `wss://<hôte>` (`ws://` pour `localhost`).
- Pour entrer : `9021` `["h", C], ["code", X]`, plus `["nip05", "pseudo@instance"]` (ChatON l'ajoute toujours, vecteur `group_join_request_nip05`). Pour une clé d'une autre instance, l'hôte le vérifie (NIP-05) et retient l'instance du membre, pour appliquer ses règles (`federation.md` § 6). Si le code est bon, le relais ajoute la clé en publiant un `9000` `["h", C], ["p", clé]`. Un membre retiré (`9001`) a besoin d'une nouvelle invitation ; un banni ne peut pas rentrer (« Modération »).
- Après être entré, le client ajoute `["group", C, "<url du relais>", <clé>]` à la partie privée de sa liste `10009` (§ 13), que tous ses appareils lisent.

### Messages

- `9` `["h", S]` + `["v","0"]`, signé par l'auteur. Dans un salon, les `9`, `7`, `9010` et les suppressions de messages voyagent **chiffrés** dans un `9011` (§ 13) : ce qui suit décrit leur forme intérieure.
- Suppression : `9005` `["h", S], ["e", id], ["k", "9"]`. Un client qui l'accepte (§ 13) efface l'événement visé de sa base ; un message visé par un `9005` accepté n'est jamais affiché.
- **Réponse** : un `9` qui porte aussi `["q", <id du parent>, <url du relais>, <clé de son auteur>]` (NIP-C7) et `["p", <clé de son auteur>]` (vecteur `group_reply`). Le parent est un message du même salon ; s'il a disparu, le client l'affiche comme « message supprimé ».
- **Modification** : un `9` qui porte aussi `["edit", <id>]` (vecteur `group_edit`) remplace le texte et les mentions du message `id`, un `9` du même salon et du même auteur. Le reste (réponse, pièce jointe, réactions, épingle) reste celui du message d'origine. Le client affiche la modification la plus récente (`created_at`, puis le plus grand id) et marque le message « modifié » ; il ignore une modification d'un autre auteur, d'un autre salon, d'un message inconnu ou d'une autre modification. Une modification n'est pas un nouveau message : elle ne compte ni dans les non-lus ni pour les notifications, et rien ne la vise (`edit`, `q`, réaction, épingle). Supprimer le message efface ses modifications avec.
- **Fil** : un `9` qui porte `["thread", <id de la racine>]` répond dans le fil de cette racine : un `9` du même salon, qui n'est lui-même ni dans un fil ni une modification (vecteur `group_thread`). Mêmes permissions qu'un message, rien de nouveau pour le relais. Le client ne l'affiche pas dans le salon : la racine montre le nombre de messages de son fil et l'heure du dernier, et le fil s'ouvre à part. Un message de fil ne compte dans les non-lus et ne notifie que s'il me mentionne. Réponses, réactions, modifications, suppressions et épingles s'y appliquent comme ailleurs. Une racine supprimée emporte l'affichage de son fil.
- **Forum** : dans un salon `forum`, chaque message hors fil ouvre un sujet. Il porte `["subject", <titre>]` (NIP-14, 1 à 100 octets), et son contenu est le premier message (vecteur `group_forum_post`). On y répond dans son fil (`thread`, ci-dessus). Le client liste les sujets, du plus récemment actif au plus ancien, et ouvre chacun comme un fil. Il n'envoie pas de message hors fil sans `subject` dans un forum ; il affiche celui qui en arrive avec le début de son texte pour titre. Rien de nouveau pour le relais : les messages sont chiffrés. Ailleurs, `subject` est ignoré.
- **Sondage** (tags de NIP-88) : un `9` dont le contenu est la question, avec 2 à 10 `["option", <id>, <libellé>]` (id `[a-z0-9]{1,8}`, uniques ; libellé de 1 à 100 octets), `["polltype", "singlechoice" | "multiplechoice"]` (absent : un seul choix) et, en option, `["endsAt", <unix>]` (vecteur `group_poll`). Le client ignore les `option` d'un message qui ne respecte pas ces règles : le message reste, sans sondage. Il s'affiche, se répond, se modifie (la question seulement), s'épingle et se supprime comme un message.
- **Vote** : `1018` `["h", S]`, `["e", <id du sondage>]`, puis un `["response", <id d'option>]` par choix (vecteur `poll_vote`). Il faut `add_reactions`, comme pour réagir. Le dernier vote d'une clé (`created_at`, puis le plus grand id) remplace les précédents ; le client date un nouveau vote au moins une seconde après son précédent, sinon deux votes de la même seconde départageraient au hasard ; un vote sans `response` retire le sien. Le client ignore un vote dont une réponse n'est pas une option du sondage, qui en a plusieurs pour un sondage à choix unique, ou daté après `endsAt`. Chacun voit le décompte et qui a voté quoi : les membres du salon lisent les votes comme les réactions.
- **Événement** (tags de NIP-52) : un `9` dont le contenu est la description (vide permis), avec `["title", <titre>]` (1 à 100 octets), `["start", <unix>]` et, en option, `["end", <unix>]` (après `start`) et `["location", <lieu>]` (1 à 256 octets) (vecteur `group_calendar_event`). Le client ignore ces tags s'ils ne respectent pas ces règles : le message reste, sans événement. Il s'affiche, se répond, s'épingle et se supprime comme un message ; le client liste aussi les événements à venir des salons qu'il lit.
- **Réponse à un événement** : `31925` `["h", S]`, `["d", <id de l'événement>]`, `["e", <id de l'événement>]`, `["status", "accepted" | "tentative" | "declined"]` (vecteur `calendar_rsvp`). Il faut `add_reactions`. Adressable : la plus récente d'une clé pour cet événement remplace les autres, datée comme un vote. Le client ignore une réponse dont `d` n'est pas `e`, ou qui ne vise pas un événement connu du salon.
- **Aperçu de lien** : un `9` peut porter `["preview", <url>, <titre>, <description>]` (vecteur `group_link_preview`). C'est **l'expéditeur** qui a lu la page en envoyant (balises `og:title` et `og:description`, sinon `<title>`) : le lecteur ne contacte jamais le site, qui ne voit donc ni son adresse IP ni qu'il a lu le message. Un seul aperçu, celui du premier lien. Le client l'ignore si `url` n'est pas en http(s) ou n'apparaît pas telle quelle dans le texte (une carte ne peut pas annoncer un autre lien que celui du message) ; il coupe le titre à 200 caractères et la description à 400. Une modification garde l'aperçu tant que le lien reste dans le texte. Pas d'image pour l'instant.
- **En train d'écrire** : `24137` `["h", S]`, contenu vide, signé par l'auteur, **éphémère** (vecteur `typing`). Le relais l'accepte de qui a `send_messages` dans le salon textuel S, ne le stocke pas, et le transmet en direct à qui a `view_channel` dans S. Il n'apprend rien que les `9011` ne lui disent déjà (qui écrit, où, quand). Le client en envoie au plus un toutes les 5 s pendant qu'on écrit, et affiche « X écrit… » 7 s après le dernier, ou jusqu'au prochain message de X.
- **Réaction** : `7` `["h", S], ["e", <id du message>], ["p", <clé de son auteur>], ["k", "9"]`, l'emoji dans `content` (NIP-25), 64 octets au plus (vecteur `group_reaction`). Le message visé est un `9` de ce salon ; une même clé ne met pas deux fois le même emoji sur un message. Il faut `add_reactions` (une exclusion temporaire le retire). La retirer : `9005` `["h", S], ["e", <id de la réaction>], ["k", "7"]` (vecteur `group_unreact`). Un client compte, pour chaque message, les réactions par emoji, moins celles visées par un `9005`.
- **Mentions** : un `9` porte `["p", <clé>]` pour chaque personne mentionnée et `["mention", <id de rôle>]` pour un rôle, `["mention", "everyone"]` pour tout le monde (vecteur `group_mention`). Le contenu garde le texte lisible (`@pseudo@instance`, `@Nom du rôle`, `@everyone`) : ce sont les tags qui comptent. Un client ignore un message qui mentionne un rôle inconnu, ou `everyone` ou un rôle sans `mentionable` sans avoir `mention_everyone` dans le salon (§ 13). Un message me mentionne s'il porte `["p", <ma clé>]` (une réponse à l'un de mes messages aussi), `everyone`, ou l'un de mes rôles.
- **Épingles** : `9010` `["h", S]` puis un `["e", id]` par message épinglé, la liste **entière**, du plus récent épinglé au plus ancien, 50 au plus (vecteur `group_pins`). Chaque `e` est un `9` de ce salon. Il faut `manage_messages`. La liste qui fait foi est le `9010` le plus récent (`created_at`, puis le plus grand id). Pour épingler ou désépingler, le client part de cette liste et envoie la liste modifiée, datée au moins une seconde après elle ; deux modérateurs en même temps : le dernier gagne. Un message supprimé reste dans la liste jusqu'au prochain `9010` ; le client l'ignore. (Avant l'étape 13c, le relais publiait la liste en `39005` `["d", S]`, vecteur `group_pins_state`.)

### Non-lus et notifications

Rien ne passe par le relais : chaque appareil garde, pour chaque salon, l'heure du dernier message lu (le premier passage compte tout l'historique comme lu), et pour chaque communauté un niveau de notification : `all` (tout message des autres), `mentions` (par défaut), `none`. Un salon est non lu s'il a un message d'un autre plus récent, avec le nombre de ceux qui me mentionnent. Pas de synchronisation entre appareils pour l'instant.

## 10. Fichiers et médias (Blossom)

Les fichiers ne passent pas par le relais. Chaque instance expose un serveur **Blossom** sur le même port (BUD-01, BUD-02) ; un message ne transporte que l'adresse du fichier et, pour une pièce jointe, sa clé.

### Envoi

- Toujours vers **sa propre instance** : `PUT https://<instance>/upload`, avec une autorisation `24242` signée (`["t","upload"]`, `["x", sha256]`, `["expiration", …]`). Seule une clé qui a un handle sur l'instance peut envoyer.
- Taille maximale : **25 Mio** par fichier. Le serveur refuse un `Content-Length` absent ou trop grand avant de lire le corps.
- Le fichier est ensuite servi par son empreinte : `GET https://<instance>/<sha256>`, sans authentification. `/mirror`, `/media` et `/report` sont désactivés.

### Pièces jointes : toujours chiffrées

- **AES-256-GCM**, une clé de 32 octets et un nonce de 12 octets tirés au hasard **par fichier**, en hexadécimal. Le chiffrement se fait dans `core` ; le serveur ne stocke que du texte chiffré.
- `x` = sha256 du fichier **chiffré** (son adresse Blossom), `ox` = sha256 du fichier **en clair**. Le client vérifie `x` avant de déchiffrer et `ox` après.
- Comme le blob est illisible sans le message, il reste lisible par empreinte sans contrôle d'accès.

**En message privé** : une rumeur NIP-17 de kind **15**, scellée et emballée comme un kind 14 (§ 5). Contenu = URL du fichier. Tags : un `p` par destinataire (§ 5, groupes), `file-type` (type MIME), `encryption-algorithm` = `aes-gcm`, `decryption-key`, `decryption-nonce`, `x`, `ox`, `size` (octets, en clair), et `name` (nom d'origine, ajout ChatON).

**Dans un salon** : un `9` (`["h", S]`) avec un tag NIP-92 `imeta` ; le contenu est une légende facultative.

**Message vocal** : une pièce jointe comme une autre, de type `audio/*` (Opus en WebM ou Ogg, sinon AAC en MP4, selon ce que l'appareil enregistre), nommée `voice-message.<ext>`, 5 minutes au plus. Le client lit tout fichier `audio/*` dans la conversation, aux mêmes règles d'hôte qu'une image (téléchargé d'office seulement depuis une instance de confiance).

```
["imeta", "url https://a.fr/<x>", "m image/png", "x <x>", "ox <ox>", "size 1234",
          "name chat.png", "encryption-algorithm aes-gcm",
          "decryption-key <64 hex>", "decryption-nonce <24 hex>"]
```

**GIF** : une pièce jointe comme une autre, de type `image/gif`, nommée `<titre>.gif`. Le client cherche par son instance (`federation.md` § 3, « GIF »), télécharge l'image choisie, la chiffre et l'envoie : le destinataire ne contacte jamais le fournisseur, qui ne sait pas où va le GIF.

### Images de communauté et de profil

- En clair (elles sont publiques, comme les `39000` et les kind 0) : `picture` dans le `9002` de la communauté ; `picture`, `banner` et les calques de `chaton` dans le profil (kind 0, § 3).
- Affichée seulement si l'URL est sur **sa propre instance** (l'hôte du relais de la communauté, le domaine NIP-05 de l'utilisateur), de la forme `https://<hôte>/<sha256>[.ext]`, et si les octets reçus ont cette empreinte.

### Téléchargement

- `core` télécharge (25 Mio au plus, empreinte vérifiée) et l'interface n'affiche que des octets rendus par `core` : la vue web ne charge jamais une URL distante.
- Automatique seulement depuis **mon instance** et **l'instance de la communauté** ; ailleurs, il faut cliquer. Un expéditeur ne peut donc pas apprendre l'adresse IP de ses destinataires avec son propre serveur.
- Le cache local garde le fichier **chiffré** ; il est déchiffré à la lecture.

## 11. Voix (LiveKit)

L'audio et les écrans partagés ne passent ni par le relais ni par Nostr. Chaque instance qui active la voix a, à côté d'elle, un serveur **LiveKit** (un SFU : il relaie les flux sans les mélanger). Nostr ne sert qu'à dire **où** parler et **qui** est là ; l'instance délivre les **jetons** LiveKit, après une authentification NIP-98. Voix et partage d'écran en v0 ; pas de caméra.

### Salons vocaux

- Un **salon vocal** est un salon (§ 9) dont le `9002` porte aussi `["livekit"]` (drapeau NIP-29), donc son `39000` aussi. Il se crée comme un salon texte, avec `livekit` dans son `9007` (§ 9, « Salons et catégories »). Son type est fixé à la création : le client renvoie `livekit` dans chaque `9002`, comme les autres tags (vecteur `voice_channel_edit_metadata`), et le relais refuse un `9002` qui l'ajoute ou le retire.
- Pas de messages texte dans un salon vocal en v0 (l'interface n'en propose pas ; le relais ne l'interdit pas).
- **Instance compatible** : `GET https://<instance>/.well-known/nip29/livekit` répond `204` si la voix est activée, `404` sinon.
- **Jeton** : `POST https://<instance>/.well-known/nip29/livekit/<salon>`, signé en NIP-98 (`u` = cette URL exacte, `method` = `POST`, `payload` = sha256 du corps), corps `{}`. Réponse `201` `{"server_url": "wss://…", "participant_token": "<JWT>"}`. `401` si l'authentification échoue, `403` si la clé n'a pas `connect` dans ce salon (§ 9 ; une exclusion temporaire le retire), `404` si le groupe est inconnu, n'est pas un salon vocal, ou si la voix est coupée, `409` si le salon est plein (« Modération vocale »).
- Le jeton est un JWT LiveKit (HS256, signé avec le secret d'API de l'instance) : `iss` = clé d'API, `sub` = `<clé publique hex>:<8 hex au hasard>` (les 64 premiers caractères sont la clé ; le suffixe permet plusieurs appareils), `nbf` et `exp` (10 minutes ; LiveKit le renouvelle pendant la session), et `video` = `{"room": <salon>, "roomJoin": true, "canPublish": true, "canSubscribe": true, "canPublishData": false, "canPublishSources": ["microphone", "screen_share"]}`. Dans un salon vocal, ces droits suivent les permissions (« Modération vocale »).
- **Présence** : le relais publie un `39004` signé par sa clé, `["d", <salon>]` puis un `["participant", <clé>]` par clé présente (plusieurs appareils comptent une fois) (vecteur `group_voice_participants`). Il le met à jour à chaque entrée et sortie, et il est lisible comme les `39000`–`39003`. Un client ne l'accepte que signé par la clé `self` du relais. On voit donc qui est dans un salon sans le rejoindre.
- Un membre retiré ou banni (`9001`), parti (`9022`) ou exclu temporairement (`9000` `timeout`) est éjecté des salons vocaux de la communauté.

### Modération vocale

- **Le jeton suit les permissions du salon** (§ 9) : `microphone` dans `canPublishSources` avec `speak`, `screen_share` avec `stream`, `canPublish` faux s'il n'en reste aucune ; un membre rendu muet n'a pas `microphone`, un membre rendu sourd a `canSubscribe` faux.
- **Limite** : avec `user_limit`, le jeton est refusé (`409`) quand le salon compte déjà autant de clés, sauf avec `move_members` ou pour une clé déjà présente (un autre appareil).
- **`POST https://<instance>/api/voice/moderate`**, signé en NIP-98 comme le jeton, corps `{"channel": <salon>, "target": <clé hex>, "action": <action>, "to": <salon>}` (`to` pour `move` seulement). Réponse `204`.
  - `mute` et `unmute`, `deafen` et `undeafen` demandent `mute_members` dans le salon. L'instance retient l'état par communauté et par clé (en mémoire : un redémarrage le perd) et l'applique aux appareils présents (`UpdateParticipant` de LiveKit) comme aux jetons suivants.
  - `disconnect` demande `move_members` et sort la clé du salon (tous ses appareils).
  - `move` demande `move_members` dans les deux salons, de la même communauté, et la clé doit avoir `connect` dans `to`. LiveKit auto-hébergé n'ayant pas `MoveParticipant`, c'est le client qui se déplace :
    - l'instance envoie à ses appareils un message de données LiveKit (`SendData`, fiable), sujet `chaton.move`, contenu `{"community": <C>, "channel": <to>}` ;
    - seul le serveur peut en émettre (les jetons ont `canPublishData` faux) : un client n'obéit qu'à un message sans participant d'origine ;
    - le client quitte la salle et demande un jeton pour `to` : pendant 15 s, une fois, la limite ne compte pas pour lui ;
    - au bout de 15 s, l'instance sort de l'ancienne salle les appareils qui y sont encore.
  - `401` si l'authentification échoue, `403` sans la permission, `404` si un salon n'est pas un salon vocal de l'instance ou si la clé n'y est pas (sauf pour `mute`, `deafen` et leur contraire, qui valent aussi pour plus tard), `400` sinon.
- **Ce que voient les autres** : le `39004` porte aussi `["muted", <clé>]` et `["deafened", <clé>]` pour les participants rendus muets ou sourds (vecteur `group_voice_participants_moderated`). Un client NIP-29 qui ne les connaît pas les ignore.
- La voix des communautés est **chiffrée de bout en bout** avec une clé tirée de leur groupe MLS (§ 13, « Vocal ») : le serveur LiveKit relaie un audio qu'il ne peut pas écouter.
- **Partage d'écran** : une piste vidéo LiveKit de source `screen_share`, dans la même salle. Qui partage se lit dans les pistes de la salle, pas dans Nostr : il faut avoir rejoint pour le voir. Un client ne s'abonne qu'à l'écran qu'on regarde. Comme l'audio, il est chiffré de bout en bout, dans un salon comme dans un appel.

### Appels en message privé (chiffrés de bout en bout)

Un MP ou un groupe (§ 5) peut lancer un appel. Le serveur LiveKit relaie l'audio et les écrans partagés **chiffrés par les clients** (LiveKit E2EE, AES-GCM) avec une clé qu'il ne voit jamais.

- **Invitation** : une rumeur **kind 14** envoyée comme un MP, à tous les membres du salon (§ 5), contenu `📞 Appel vocal` (ce que montrent les autres clients NIP-17 ; ChatON l'ignore), avec le tag `["call", <id>, <url>, <clé>]` (vecteur `call_rumor`) :
  - `id` : 16 octets au hasard, en hexadécimal ;
  - `url` : l'adresse `https` de l'instance qui délivre les jetons : **celle de l'appelant**, ou, si elle ne lui en donne pas (voix coupée, panne), celle d'un autre membre, dans l'ordre du salon ;
  - `clé` : 32 octets au hasard, en hexadécimal, la clé de chiffrement de l'audio.
- **Fin** : une rumeur kind 14 `["call-end", <id>]`, contenu `Appel terminé` (vecteur `call_end_rumor`). Dans un appel à deux, envoyée par celui qui raccroche le premier (ou par l'appelant sans réponse) ; l'autre, en la recevant, quitte l'appel sans en renvoyer. Dans un groupe, envoyée par le dernier participant qui part, ou par l'appelant sans réponse. Les deux côtés ont ainsi le début (l'invitation) et la fin de l'appel dans la conversation.
- **Sonnerie** : une invitation venue de quelqu'un d'autre, dont le `created_at` a moins de **60 s**, sonne jusqu'à ce que je rejoigne, refuse, reçoive son `call-end` ou que 60 s passent. Rejoindre demande toujours un geste de l'utilisateur.
- Le client refuse une invitation dont `url` n'est l'instance d'aucun membre du salon (domaine de son NIP-05 vérifié, ou le mien), pour la même raison qu'au § 10 : un expéditeur ne doit pas pouvoir faire contacter un serveur de son choix.
- **Jeton** : `POST <url>/api/voice/call`, signé en NIP-98, corps `{"id": <id>, "members": [<clé hex>…]}` (tout le salon, moi compris). L'instance vérifie que la clé signataire est dans `members`, qu'il y a de 2 à 10 clés distinctes, et qu'**au moins une a un handle** chez elle. La salle LiveKit est `call-` + hex(sha256(`"chaton-call-v0|" + id + "|" + clés triées jointes par ","`)) : la même pour tous, sans rien stocker. Réponse au même format que pour un salon vocal.
- **Chiffrement** : les 32 octets de `clé` sont la clé partagée de LiveKit E2EE (AES-GCM, options par défaut). **La clé ne voyage que dans la rumeur NIP-17** : elle n'est jamais dans la demande de jeton, ni nulle part ailleurs côté serveur.
- **Ce que l'instance apprend** : qui appelle qui (`members`), quand et depuis quelles adresses IP. Jamais le contenu. Les participants ne voient pas les adresses IP les uns des autres (tout passe par le SFU).
- **Entre instances** : chacun demande son jeton à `url`, même s'il est inscrit ailleurs ; la règle « au moins un membre local » le couvre. Une instance sans voix n'empêche donc pas ses utilisateurs d'appeler quelqu'un dont l'instance l'a ; c'est alors celle-ci qui apprend qui appelle qui.

## 12. Présence

Statuts publiés : `online`, `idle` (absent), `dnd` (ne pas déranger). **Hors ligne**, c'est l'absence de signal. **Invisible** ne publie rien, sauf une fois `offline`, qui remplace le dernier signal de l'appareil au lieu de le laisser vivre 150 s.

### Mon statut, sur tous mes appareils

Le statut que je choisis (`online`, `idle`, `dnd` ou `invisible`) et un compteur `epoch` sont dans un `30078` (NIP-78) `["d", "chaton/presence"]` de ma clé, sur mon relais, contenu `{"status": …, "epoch": n, "receipts": bool}` chiffré pour moi-même (NIP-44, comme mes blocages). Chaque appareil le relit au démarrage puis régulièrement. Un appareil passe de lui-même à `idle` après 10 minutes sans activité, ou quand l'app est cachée (arrière-plan, fenêtre réduite), si le statut choisi est `online`. **Ne pas déranger** coupe les notifications de l'appareil (messages privés, salons, sonneries), c'est le client qui décide.

### En message privé, sans dévoiler mes contacts

- **Clé de présence** : secret = `sha256("chaton-presence-v0" || ma clé secrète (32 octets) || epoch (8 octets, gros-boutiste))`, la même sur tous mes appareils. Rien ne la relie publiquement à moi.
- Chaque rumeur que **j'envoie** (kinds 14 et 15, § 5) porte `["presence", <clé publique de présence>, <url de mon relais>]`. Seuls les gens à qui j'ai écrit l'apprennent ; quelqu'un dont je n'ai jamais accepté la demande, jamais.
- Chaque appareil publie toutes les 60 s, sur mon relais, un **`24136`** signé par la clé de présence : `["status", s]`, `["device", <id aléatoire de l'appareil>]`, `["v","0"]`, contenu vide (vecteur `presence`).
- Le relais n'accepte un `24136` sans `h` que d'une connexion authentifiée (NIP-42) comme un utilisateur de l'instance. Il ne le stocke pas : il garde en **mémoire** le dernier par clé et par connexion, l'oublie à la fermeture de la connexion ou après **150 s**, et le sert (requête ou diffusion) à qui demande cet auteur.
- **Bloquer** quelqu'un fait `epoch + 1`, donc une nouvelle clé, que les autres apprennent avec mon prochain message (en attendant, ils me voient hors ligne). L'ancienne clé publie aussitôt `offline`.

### Dans une communauté

Le même `24136`, mais signé par **mon identité** avec `["h", <communauté>]`, publié sur le relais de la communauté (vecteur `presence_community`). Le relais l'accepte d'un membre authentifié comme cette clé, et ne le sert qu'à ses membres. Mêmes règles de mémoire.

### Lire

Le client s'abonne (`REQ` sans `since`, gardé ouvert) aux `24136` de ses contacts (par clé de présence) et de ses communautés (`#h`) : le relais répond avec les signaux en mémoire, puis transmet chaque nouveau signal en direct. Il renouvelle l'abonnement quand un nouveau contact lui écrit ou que ses communautés changent. Il lit ceux d'un contact sur le relais de l'instance de son handle vérifié, jamais sur un relais choisi par l'expéditeur (le relais du tag sert aux clients qui le vérifient autrement). Par personne, il garde le dernier statut de chaque appareil (`device`) de moins de 150 s (`offline` l'efface), et affiche le plus présent : `dnd` avant `online`, avant `idle` ; sans rien, hors ligne.


## 13. Communautés chiffrées (MLS)

Le contenu d'une communauté est chiffré de bout en bout avec **MLS** (RFC 9420). Le relais garde son rôle NIP-29 (membres, rôles, permissions, modération) et devient le **service de livraison** de MLS : il ordonne les changements de groupe et stocke du chiffré, sans pouvoir le lire. Ce qu'il voit encore est listé dans [`security.md`](security.md).

| Élément | Protégé par | Étape |
|---|---|---|
| Messages, réponses, mentions, pièces jointes (la clé du fichier est dans le `9`, § 10) | groupe MLS | 13c |
| Réactions, épingles, suppressions de messages | groupe MLS | 13c |
| Salons vocaux | clé dérivée du groupe MLS | 13d |
| Noms, sujets, descriptions, images, catégories, noms de rôles | clé de métadonnées | 13e |
| Statut de présence, raisons de modération | clé de métadonnées | 13e |

### Groupes

- Suite MLS : `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519` (0x0001).
- **Un groupe MLS par audience** : un pour la communauté C (tous ses salons publics, texte et vocaux), un par salon privé S. Ci-dessous, G désigne l'identifiant NIP-29 de cette audience (C ou S). L'identifiant MLS du groupe est G (ses octets ASCII) : un client refuse un GroupInfo d'un autre identifiant.
- **Qui doit être dans G** : les membres de C (`39002`) ; pour un salon privé, ceux qui y ont `view_channel` (§ 9). La liste NIP-29, tenue par le relais, fait autorité ; le groupe MLS la suit.
- **Un membre MLS = un appareil.** Sa clé de signature MLS (Ed25519) est propre à l'appareil et ne le quitte pas. Sa credential est `basic`, d'identité **96 octets** : la clé publique Nostr de l'utilisateur (32), puis sa **liaison** (64), une signature Schnorr (BIP-340) par cette clé de `sha256("chaton-mls-leaf-v0" ‖ clé de signature MLS de la feuille)` (vecteur `mls_credential`). La liaison prouve que l'appareil est à cette personne : sans sa clé Nostr, personne ne peut mettre dans un arbre une feuille à son nom. L'identité d'une feuille, plus bas, est la clé Nostr (les 32 premiers octets).
- **Liaison valide** : 96 octets, une clé Nostr valide, et une signature qui se vérifie pour la clé de signature de *cette* feuille. Une feuille sans liaison valide est traitée comme un commit bloquant (« Changements ») : le client ne l'accepte nulle part, ni dans un arbre où il entre, ni dans un commit, ni dans un KeyPackage.
- **L'enveloppe** reste le lien pour les changements : chaque changement voyage dans un événement signé par l'identité, et les clients vérifient que l'identité MLS concernée est bien son auteur.
- **On entre seul**, par *external commit* (RFC 9420 § 12.4.3.2), à partir de l'état publié du groupe (`9013`). Personne n'a besoin d'être en ligne. Pas de KeyPackage pour les communautés (les MP en MLS, plus tard, utiliseront ceux de Marmot, kind `30443`).
- Le GroupInfo porte l'arbre (extension `ratchet_tree`). Les messages sont remplis à un multiple de 256 octets. Un client garde les clés des 5 epochs précédents, pour les messages arrivés après un changement.
- Le client garde son état MLS chiffré sur disque, la clé dans le trousseau de l'OS.

### Kinds

| Kind | Usage | Vecteur |
|---|---|---|
| **9011** | Message chiffré d'un salon : un événement du § 9 dans un message applicatif MLS | `mls_message` |
| **9012** | Changement du groupe : un commit MLS | `mls_commit` |
| **9013** | État du groupe : un GroupInfo MLS, pour y entrer | `mls_group_info` |

Le contenu de chacun est le message MLS (encodage TLS de RFC 9420) en base64. Comme les autres événements d'une communauté, ils ne sont lisibles que par ceux qui doivent être dans G (« Lecture », § 9) ; un `9011` suit les règles des messages de son salon.

### État du groupe (`9013`)

`9013` `["h", G], ["epoch", n], ["leaf", "1"]`, contenu = GroupInfo.

- **`epoch` = 0 : nouveau groupe**, à la création ou pour repartir de zéro. Il faut `manage_community` pour une communauté, `manage_channels` ou `manage_roles` dans le salon pour un salon privé. Le relais efface alors tous les `9012` et `9013` précédents de G.
- **`epoch` > 0** : publié par un membre de G après un changement. n doit être l'epoch courant du relais pour G. Le relais efface les `9013` de G plus anciens, sauf celui d'epoch 0 : son id marque la **génération** du groupe, et un client qui en voit un autre que le sien sait que le groupe a été recréé.
- 1 Mio au plus (l'arbre pèse environ 300 octets par appareil, soit 90 ko pour 300 appareils).
- **Avant d'y entrer**, le client vérifie la liaison de chaque feuille de l'arbre (extension `ratchet_tree`). Une seule invalide : il n'entre pas, et le groupe est recréé par qui en a la permission. Un client déjà dans G qui trouve une feuille invalide dans son propre arbre fait de même.
- **Le client vérifie l'auteur**, sans se fier au relais : il ignore un `9013` d'epoch 0 dont l'auteur n'a pas la permission ci-dessus (pour un salon de MP, § 15 : son propriétaire), et un `9013` d'epoch > 0 dont l'auteur n'est pas membre de G. Sans cela, le relais pourrait publier un GroupInfo de sa façon, dont il tient les clés des feuilles, et lire tout ce qui suit.

### Passage aux feuilles liées

Une credential de 32 octets (d'avant la liaison) est une liaison invalide.

- Au démarrage, un appareil à jour qui a encore une credential de 32 octets garde sa clé de signature, se fait une credential liée, republie son KeyPackage (§ 15) et oublie ses groupes : il y rentre comme un nouvel appareil.
- Les groupes qui ont encore des feuilles d'avant sont bloqués pour les clients à jour, et recréés par qui en a la permission (« Changements »). Rien de ce qui a été lu n'est perdu.
- **Le relais** refuse un `9012` ou un `9013` sans le tag `["leaf","1"]` : un client d'avant n'entre plus dans un groupe (il doit se mettre à jour), au lieu de le bloquer à chaque fois. Le tag déclare, le relais ne le vérifie pas : un client qui ment produit une feuille invalide, que les autres refusent comme tout commit fautif.

### Changements (`9012`)

`9012` `["h", G], ["epoch", n], ["leaf", "1"], ["add", <clé>]…, ["remove", <clé>]…`, contenu = commit. Les tags **déclarent** l'effet du commit, pour que le relais l'autorise sans le lire.

- **Un commit par epoch.** n est l'epoch sur lequel le commit est construit. Le relais ne l'accepte que si n est son epoch courant pour G, puis passe à n + 1. Le second à arriver reçoit `invalid: epoch taken` : son client lit le commit gagnant, l'applique, puis recommence si c'est encore utile. L'epoch courant est le nombre de `9012` acceptés depuis le dernier `9013` d'epoch 0 ; le relais le recalcule au démarrage.
- **L'auteur** doit être dans G.
- **`add`** : seulement l'auteur lui-même (external commit).
- **`remove`** : l'auteur lui-même (l'un de ses appareils), ou une clé qui ne doit plus être dans G (retirée, bannie, partie, ou sans `view_channel` dans le salon privé). Une clé qui doit rester dans G ne peut être retirée que par elle-même.
- Sans `add` ni `remove` : l'auteur renouvelle ses clés. C'est permis.
- Le relais garde tous les commits depuis le dernier epoch 0 (1 ko environ chacun) : un appareil resté hors ligne les rejoue dans l'ordre.

**Vérifié par chaque client avant d'appliquer un commit** :

- l'expéditeur MLS est l'auteur : l'identité de sa feuille pour un commit de membre, celle de la nouvelle feuille pour un external commit ;
- les identités ajoutées sont exactement les `add`, les identités retirées, hors l'auteur, exactement les `remove` (un external commit retire de lui-même une ancienne feuille de l'auteur qui avait la même clé de signature) ;
- `epoch` est l'epoch MLS du commit ;
- il ne contient que des propositions Add (par external commit), Remove, Update et ExternalInit ;
- toute feuille qu'il ajoute ou remplace (Add, Update, nouvelle feuille d'un external commit, chemin de l'auteur) porte une liaison valide.

Un commit qui échoue à ces vérifications, ou que MLS refuse, **bloque** le groupe : aucun client honnête ne peut aller au-delà. Un client qui a la permission de le faire recrée alors le groupe (`9013` d'epoch 0), et les autres y entrent. Rien de ce qui a été lu n'est perdu : chacun garde les messages déchiffrés (« Messages »). L'auteur du commit fautif est identifié par sa signature : on peut le bannir.

### Suivre les membres (client)

À chaque synchronisation, pour chaque groupe dont il doit faire partie, le client :

1. **Crée le groupe** s'il n'existe pas (aucun `9013`) et qu'il en a la permission.
2. **Rattrape** : il applique les `9012` qui lui manquent, dans l'ordre des epochs.
3. **Entre** s'il n'est pas dans le groupe courant (nouveau membre, nouvel appareil, groupe recréé, accès à un salon privé) : external commit sur le `9013` d'epoch le plus haut, avec `["add", moi]`.
4. **Retire** les feuilles dont l'identité ne doit plus être dans G. Plusieurs clients le tentent en même temps : le premier commit accepté suffit, les autres reçoivent `invalid: epoch taken`, l'appliquent et n'ont plus rien à faire.
5. **Publie l'état** : si le dernier `9013` est en retard sur son epoch (après son propre commit, par exemple), il publie le sien.

Partir (`9022`) ne demande rien de plus : les autres retirent la feuille (4).

### Messages (`9011`)

`9011` `["h", S], ["k", <kind intérieur>]`, contenu = message applicatif MLS, chiffré dans le groupe de S (C si S est public, S s'il est privé).

Le message applicatif contient un **événement Nostr complet, signé par l'auteur** (JSON NIP-01) : un `9`, `7`, `9005`, `9010`, `1018` ou `31925` du § 9, avec `["h", S]`. Ce sont ses formes « intérieures » ; leurs vecteurs du § 9 restent valables.

**Le relais** applique les permissions selon `k`, sans voir ni le texte, ni la cible d'une réaction, ni les mentions :

| `k` | Il faut |
|---|---|
| `9` | `send_messages` dans un salon texte, et le mode lent |
| `7` | `add_reactions` dans un salon texte |
| `9005` | `view_channel` |
| `9010` | `manage_messages` |
| `1018`, `31925` | `add_reactions` dans un salon texte |

**Le client**, après déchiffrement, ignore le message sauf si l'événement intérieur est valide (id, signature), que son auteur est à la fois l'auteur de l'enveloppe et l'identité MLS de l'expéditeur, que son kind est `k`, son `h` est S, et son `created_at` à 10 minutes près de celui de l'enveloppe. Il applique ensuite les règles que le relais appliquait au clair (§ 9, « Messages ») :

- mentions : un rôle connu ; `everyone`, ou un rôle sans `mentionable`, exige `mention_everyone`. Sinon le message est ignoré ;
- réaction : un emoji de 1 à 64 octets, sur un `9` connu du même salon, une seule fois par emoji et par clé ;
- suppression (`9005` intérieur) : chaque cible est un `9` ou un `7` connu du même salon, de l'auteur de la suppression ou avec `manage_messages`. Acceptée, elle efface ses cibles de la base ;
- épingles : `manage_messages`, 50 au plus ; le `9010` le plus récent fait foi (§ 9, « Messages ») ;
- vote : sur un sondage connu du même salon, selon les règles de § 9, « Vote » ;
- réponse à un événement : sur un événement connu du même salon (§ 9, « Réponse à un événement »).

Les permissions sont celles que le client connaît au moment où il ouvre le message. Une cible inconnue (pas encore reçue, ou déjà supprimée) fait ignorer la réaction ou la suppression. Le client s'applique les mêmes règles avant d'envoyer : il refuse ce que les autres ignoreraient.

Ensuite :

- Le client **garde l'événement intérieur dans sa base**, comme s'il l'avait reçu en clair. Les réponses (`q`), réactions, épingles et suppressions visent l'**id de l'événement intérieur**. Le relais ne peut donc pas effacer le chiffré d'un message supprimé : il reste stocké, illisible pour lui comme pour les nouveaux venus.
- **Ordre** : l'en-tête MLS d'un message porte son epoch. En rattrapage, le client traite les messages d'un epoch, puis le commit qui suit, et ainsi de suite. Reçu en direct d'un epoch qu'il n'a pas atteint, un message attend que le client ait rattrapé les commits. Chaque message ne s'ouvre qu'une fois (MLS efface la clé après usage) : le client garde l'événement intérieur, pas de quoi le rouvrir.
- **Historique** : un nouveau membre, ou un nouvel appareil, lit ce qui est envoyé **après** son entrée. Un message chiffré par un membre qui n'a pas encore vu l'entrée d'un autre ne sera pas lisible par ce dernier.
- Le relais refuse un `9`, un `7` ou un `9010` en clair, et un `9005` en clair qui vise un `9011`. Ce qui a été envoyé en clair avant l'étape 13c reste lisible et le client l'affiche.

### Vocal

La clé d'un salon vocal V est `MLS-Exporter("chaton-voice", V, 32)` dans le groupe de V, à l'epoch courant. Elle sert de clé partagée à LiveKit E2EE (AES-GCM, options par défaut), comme pour les appels en MP (§ 11), à l'index `epoch mod 16` du trousseau. Elle change à chaque entrée et sortie du groupe : un membre retiré n'entend plus rien après le commit qui le retire.

- En entrant dans le salon, le client pose la clé de son epoch à son index, et chiffre ce qu'il publie avec.
- À chaque nouvel epoch (commit appliqué), il pose la nouvelle clé à son index, sans toucher aux autres, et chiffre désormais avec elle. Chaque trame porte son index : un participant encore à l'epoch d'avant reste lisible par ceux qui l'ont connu, et le devient pour les autres dès qu'il passe au suivant.
- Un nouveau venu n'a que la clé de son epoch : il n'entend que ceux qui y sont passés.

### Clé de métadonnées (étape 13e)

- 32 octets tirés par le créateur de la communauté. Elle ne change pas avec les epochs.
- Elle chiffre, en NIP-44 v2 avec elle comme clé de conversation : les valeurs de `name`, `about`, `picture` et `banner` des `9002` de la communauté et de ses salons, les noms des catégories et des rôles, le statut des `24136` de la communauté, et le contenu (la raison) des `9001` et des `9000` d'exclusion.
- Elle voyage dans le **lien d'invitation**, après un `#` : `<hôte>'<C>/<X>#<clé en base64url>` (sans remplissage). Ce texte ne passe jamais par le relais. Elle servira aussi à l'aperçu d'une invitation, quand il existera.
- Mes appareils la gardent dans ma `10009`, dans sa partie privée (NIP-51, `content` chiffré pour moi en NIP-44) : `["group", C, <url du relais>, <clé en base64url>]`. Un appareil lié la lit donc de lui-même (§ 8). La partie publique est vide : mes communautés n'y sont plus visibles de tous. Un client lit encore les `group` publics d'une liste d'avant, et les y retire à sa prochaine publication.
- Valeur chiffrée : le texte NIP-44 v2 (base64) avec la clé comme clé de conversation ; une valeur vide reste vide. Les réglages (`9002`) sont chiffrés **toujours de la même façon** : nonce = `SHA-256("chaton-meta-nonce" ‖ clé ‖ valeur)`. Le relais compare un `9002` au précédent pour savoir ce qui change (§ 9) ; il voit donc quels réglages changent, et quelles valeurs sont égales. Les statuts et les raisons ont un nonce aléatoire : quatre statuts chiffrés à l'identique se reconnaîtraient.
- Le relais accepte ces valeurs à leur taille chiffrée : noms 260 octets, sujet 1456, raison 772 ; statut d'un `24136` avec `h` de 1 à 200 octets, quelconque (celui sans `h`, sur mon relais, reste en clair).
- Le client ouvre chaque valeur avec la clé de la communauté ; une valeur qui ne s'ouvre pas (communauté d'avant, ou sans clé) s'affiche telle quelle.
- Un membre retiré garde la clé, mais le relais ne lui sert plus rien de la communauté (§ 9, « Lecture »). Changer de clé : plus tard.

## 14. Qui est qui

Un handle mène à une clé par l'annuaire de son instance (NIP-05). Une instance malveillante, ou piratée, peut répondre une autre clé. Deux défenses, côté client seulement :

### Numéro de sécurité

- Pour deux clés A et B : `SHA-512("chaton-safety-number-v0" ‖ min(A, B) ‖ max(A, B))`, clés x-only de 32 octets comparées octet par octet. Les 60 premiers octets donnent 12 groupes de 5 chiffres : chaque tranche de 5 octets, lue en grand-boutiste, modulo 100 000, complétée de zéros à gauche.
- Le même des deux côtés. On le compare en personne ou en appel ; s'il est identique, chacun a la bonne clé de l'autre. L'utilisateur peut alors marquer la personne **vérifiée**.
- Exemple : pour `79be667e…16f81798` et `c6047f94…5c709ee5` (les clés de 1 et 2), `24971 68857 03136 67493 11577 83333 91120 35182 16500 86589 45776 85931` (test `first_key_seen_stays_until_another_is_accepted`).

### Changement de clé

- Le client retient, pour chaque handle vérifié (NIP-05), la première clé qu'il y a vue (confiance au premier usage).
- Si le handle mène ensuite à une autre clé, le client l'affiche avec un avertissement : ce n'est peut-être plus la même personne. Une migration de compte (`federation.md`) garde la clé ; seul un nouveau compte en change.
- L'utilisateur accepte la nouvelle clé, ou la vérifie (ce qui l'accepte aussi).
- `pseudo@a.fr` et `pseudo@b.fr` sont deux handles : rien à comparer entre eux.
- Ce que l'appareil retient (clés vérifiées, clé de chaque handle) reste sur lui, dans `trust.json` ; un nouvel appareil repart de zéro.

## 15. Messages privés en MLS (étape 13h)

Les MP passent en MLS, comme les communautés (§ 13) : **confidentialité persistante** (qui vole ma clé ne lit pas les MP passés stockés sur les relais), membres modifiables, groupes de plus de 10. NIP-17 (§ 5) reste pour parler à qui n'a pas de client MLS.

### Le salon

- Un **salon** R (identifiant `[a-z0-9]{12}`, tiré par son créateur) est **hébergé par le relais de son créateur**, comme une petite communauté. Ce relais range ses commits (un par epoch) et n'en sert le contenu qu'à ses membres, de n'importe quelle instance. L'identifiant MLS du groupe est R.
- **`9014` : la liste des membres.** `["h", R], ["p", <clé>]…`, contenu vide, signé par le **propriétaire** (vecteur `dm_room`). Le premier `9014` de R crée le salon : son auteur en est le propriétaire, et doit être un utilisateur de ce relais. Ensuite, seul le propriétaire publie un `9014`, qui remplace le précédent (le relais efface l'ancien). La liste compte le propriétaire, et de 2 à **50** clés.
- **Partir** : `9022` `["h", R]` d'un membre. Le relais le retire de la liste, jusqu'à un `9014` plus récent qui le nommerait.
- **Qui doit être dans le groupe** : les clés du dernier `9014`, moins celles qui sont parties depuis.
- **Lecture** : les événements de R ne sont servis qu'aux membres (NIP-42). **Écriture** : `9011`, `9012`, `9013`, `9022` seulement par un membre ; un `9011` porte `["k", "14"]`, `["k", "15"]`, `["k", "9018"]` (délai des messages éphémères, § 5), `["k", "7"]` ou `["k", "5"]` (réaction, suppression, § 5), et peut porter `["expiration", …]` (NIP-40), celui de sa rumeur. Le relais n'applique pas aux salons les règles d'instance (`federation.md` § 6) : en MP, le blocage d'instance est fait par le client (§ 5).

### Groupe MLS

Mêmes suite, credential, enveloppes et vérifications qu'au § 13 (`9012`, `9013`), avec ces différences :

- **`9013` d'epoch 0** : par le propriétaire seulement (créer ou recréer le groupe).
- **`add`** : toute clé de la liste (pas seulement l'auteur) : le propriétaire ajoute les autres.
- **`remove`** : l'auteur lui-même, ou une clé qui n'est plus dans la liste.

### Entrer

- **KeyPackage** : chaque appareil publie sur le relais de son instance un `30443` `["d", <id de l'appareil>], ["mls_protocol_version", "1.0"], ["mls_ciphersuite", "0x0001"]`, contenu = son KeyPackage MLS en base64 (vecteur `key_package`). Sa credential porte ma liaison (§ 13), pour ma clé Nostr, auteur de l'événement ; il porte l'extension *last resort* (déclarée aussi dans les capacités de sa feuille, sinon il n'est pas valide), donc sert plusieurs fois. L'appareil le remplace à chaque démarrage. Lisible par tous.
- **Créer** : le créateur publie le `9014`, crée le groupe, publie son `9013` d'epoch 0, puis un commit qui ajoute **tous les appareils connus** des autres membres (leurs `30443`, lus sur les relais de leur handle, `federation.md` § 3), avec un `add` par clé.
- **Welcome** : le créateur envoie le Welcome MLS à chaque membre ajouté, dans un **gift wrap** (NIP-59, comme un MP) : rumeur `444` `["h", R], ["relay", <url du relais hôte>], ["nip05", <handle du créateur>]`, contenu = Welcome en base64 (vecteur `dm_welcome_rumor`, non signée). Le destinataire vérifie ce handle (§ 5) et n'accepte le salon que si le relais est sur l'instance de ce handle. Chaque appareil y trouve sa part (le Welcome est chiffré pour l'init key de son KeyPackage) et entre au groupe à cet epoch : il lit **le premier message**, même envoyé pendant qu'il était hors ligne.
- **Plus tard** (nouvel appareil, appareil sans `30443`, groupe recréé) : external commit sur le dernier `9013`, comme au § 13. L'appareil lit ce qui suit son entrée ; un appareil lié reçoit le reste de l'appareil qui le lie (§ 8, « Historique des MP »).
- **Ajouter quelqu'un** : le propriétaire publie un nouveau `9014`, puis un commit avec ses appareils et un Welcome, comme à la création. **Retirer** : un nouveau `9014` sans lui ; les clients retirent ses feuilles (§ 13, « Suivre les membres »).
- Côté client, seul un **groupe** (3 membres ou plus) change de membres, et il en garde au moins 3 : un 1:1 reste un 1:1 (§ 5). Ajouter à un 1:1 crée un nouveau groupe. Chaque nouveau membre doit avoir un `30443`.
- **Prévenir qui est retiré** : il ne lit plus R, pas même le `9014` qui le retire. Le propriétaire lui envoie donc, dans un gift wrap, une rumeur `9016` `["h", R]` au contenu vide (vecteur `dm_removed_rumor`). Son client ne la croit que si son auteur est le propriétaire de R.
- **Fin d'un salon pour moi** : quand je pars (`9022`), quand je suis retiré, ou quand un groupe tombe sous 3 membres par des départs (il se confondrait avec le 1:1 des deux qui restent), mon client oublie le groupe MLS et garde la conversation **en lecture seule** : il n'y écrit plus, ni en MLS ni en NIP-17, pour ne pas recréer le groupe sans le vouloir. Un nouveau Welcome dans R la rouvre.

### Messages

- `9011` `["h", R], ["k", "14", "15", "9018", "7" ou "5"]`, avec l'`expiration` de sa rumeur s'il en a une, contenu = message applicatif MLS du groupe R (vecteur `dm_mls_message`).
- Le message applicatif contient une **rumeur** 14, 15, 9018, 7 ou 5 du § 5 (JSON NIP-01 **sans** `sig`), dont l'auteur (`pubkey`) doit être l'identité MLS de l'expéditeur et l'auteur de l'enveloppe ; son kind est `k`, et son `created_at` à 10 minutes près de celui de l'enveloppe. Ses `p` peuvent nommer une liste plus ancienne (envoyée avant un changement) : le client l'affiche sous les membres actuels du salon. Elle reste non signée : le déni partiel du § 5 est le même (l'enveloppe signée couvre le chiffré).
- Les appels (§ 11), noms de groupe (`subject`) et pièces jointes passent par ces mêmes rumeurs.
- **Réveil** : après chaque `9011`, l'expéditeur envoie à chaque autre membre un gift wrap (vers ses relais de MP, comme un MP) qui contient une rumeur `9015` `["h", R]` au contenu vide (vecteur `dm_wake_rumor`). Il déclenche la notification push de l'instance du membre (§ 5, `federation.md` § 3). Le client en profite pour relire les `9011` récents de R, au cas où l'un d'eux ne lui serait pas parvenu en direct ; ceux déjà ouverts ne s'ouvrent pas deux fois. Ça coûte un gift wrap par membre, comme NIP-17, mais sans le message.
- **Garder** : un message ne s'ouvre qu'une fois. Le client garde la rumeur ouverte dans sa base locale, dans un événement à lui jamais publié (kind `4444`, contenu = la rumeur en JSON).
- La conversation d'un salon est celle de ses **membres actuels** : quand ils changent, tout son historique passe sous la nouvelle liste (l'historique NIP-17 d'avant reste sous l'ancienne). La conversation d'un 1:1 reste celle de [moi, lui] (§ 5). Si deux salons existent pour les mêmes deux personnes (créés en même temps), le client lit les deux et écrit dans celui dont le premier `9014` est le plus ancien (puis le plus petit id).

### MLS ou NIP-17

Le client écrit en MLS si **chaque autre membre** a au moins un `30443` ; sinon en NIP-17, comme avant (et 10 membres au plus). Une conversation NIP-17 existante garde son historique ; elle passe en MLS au premier message après que tous ont un `30443`.

### Limites

- Si l'instance hôte disparaît, le salon disparaît avec elle : ses membres en recréent un ailleurs (plus tard, le client le fera de lui-même).
- Le relais hôte voit qui est dans quel salon, qui écrit quand, et la taille arrondie des messages ; pas leur contenu ni leur nom (`subject`).
- Le `9016` qui prévient un membre retiré n'est envoyé qu'une fois : perdu, son client ne l'apprend que par le refus du relais quand il écrit.
