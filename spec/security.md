# Sécurité : modèle de menace

Ce que ChatON protège, contre qui, et ce qu'il ne protège pas. Les formats sont dans [`protocol.md`](protocol.md).

## Qui peut attaquer

| Adversaire | Ce qu'il a |
|---|---|
| **Le réseau** | Le trafic entre l'app et les instances, entre instances. |
| **L'instance hôte** | Le serveur (relais, annuaire, fichiers, LiveKit) qui héberge mon compte ou une communauté : sa base, ses journaux, son trafic. Elle peut être curieuse, compromise ou saisie. |
| **Une autre instance** | Celle d'un contact ou d'une communauté où je suis entré. |
| **Un membre malveillant** | Quelqu'un d'admis dans une communauté ou un MP. |
| **Un appareil volé** | Un de mes appareils, déverrouillé ou non. |

## Ce qui est protégé

- **Le réseau ne voit rien** : tout passe en TLS (`wss://`, `https://`), sauf `localhost`.
- **Personne ne peut écrire à ma place.** Chaque événement est signé par la clé de son auteur (§ 1). Une instance peut supprimer, retarder ou refuser un événement ; elle ne peut pas en fabriquer ni en modifier un.
- **Messages privés** (§ 5) : texte, fichiers et appels sont chiffrés de bout en bout. L'instance ne voit pas l'expéditeur d'un MP (clé jetable) ; elle voit le destinataire (`p`), la taille et l'heure, brouillée de deux jours.
- **Communautés** (§ 13) : messages, réponses, mentions, réactions, épingles, suppressions, fichiers et voix sont chiffrés de bout en bout (MLS). Les noms, sujets, images, catégories, noms de rôles, statuts de présence et raisons de modération le sont avec la clé de métadonnées, qui voyage dans le lien d'invitation, jamais par le relais (§ 13).
- **Mes communautés** : ma liste `10009` est chiffrée pour moi ; personne ne lit de quelles communautés je suis membre (l'instance de chacune le sait).
- **Après un départ** : un membre retiré, banni ou parti ne déchiffre plus rien de ce qui est envoyé après le commit qui le retire, ni la voix (§ 13).
- **Confidentialité persistante dans les communautés** : MLS efface les clés après usage. Qui vole un appareil ne déchiffre pas, avec ses clés, le chiffré que le relais a stocké hier (il lit en revanche ce que la base locale garde, ci-dessous).
- **Liaison d'appareils** (§ 8) : la clé ne passe qu'entre mes deux appareils, chiffrée par SPAKE2 ; l'instance relaie sans pouvoir la lire, et ne la stocke jamais.
- **Clés sur l'appareil** : dans le trousseau de l'OS (Keychain, Keystore, Secret Service), jamais en clair sur disque.
- **Base locale** : les messages déchiffrés qu'elle garde sont chiffrés sur le disque (SQLite3 Multiple Ciphers, ChaCha20-Poly1305), avec une clé dérivée de ma clé secrète, comme l'état MLS (`mls.bin`). Copier le dossier de l'app ne suffit pas : il faut aussi le trousseau.
- **Fichiers servis par l'instance** : chaque réponse porte `X-Content-Type-Options: nosniff` et `Content-Security-Policy: default-src 'none'; sandbox`. Un fichier envoyé (un SVG, une page HTML) n'exécute jamais de script sur l'origine de l'instance. Le serveur coupe une connexion qui n'envoie pas ses en-têtes en 10 s.

## Ce que l'instance hôte voit encore

C'est ce dont elle a besoin pour faire son travail, et rien ne le cache aujourd'hui :

- **Comptes** : handles, clés publiques, profils (kind 0), adresses IP, heures de connexion.
- **Communautés** : la liste des membres, leurs rôles et les permissions de ces rôles, l'identifiant des salons et des catégories, les surcharges de permissions, le mode lent ; qui poste dans quel salon, quand, quel genre d'événement (`k` : message, réaction…), et la taille arrondie à 256 octets ; qui est dans quel salon vocal (`39004`) ; les invitations et leurs utilisations ; les bans et exclusions (pas leur raison). Des réglages chiffrés, quand ils changent et lesquels sont égaux, et la taille arrondie des noms (§ 13).
- **Présence** : en MP, qu'une clé de présence est en ligne, sans savoir de qui ; dans une communauté, qui est en ligne (pas son statut).
- **Appels en MP** : qui appelle qui, quand.
- **MP en MLS** (§ 15) : l'instance du créateur d'un salon voit ses membres, qui écrit quand, et la taille arrondie des messages ; les instances des membres voient arriver un réveil (gift wrap) à chaque message.
- **Fichiers** : leur taille et qui les envoie ; jamais leur contenu.

## Ce qui n'est pas protégé

- **Un membre lit ce qu'il a le droit de lire**, et peut le copier ou le montrer. Les messages de communauté sont signés : il peut prouver à un tiers qui a écrit quoi.
- **Historique pour un nouveau venu** : il ne lit que ce qui suit son arrivée, et un nouvel appareil aussi dans les communautés. C'est voulu. En MP, l'appareil qui me lie un nouvel appareil lui passe l'historique qu'il a déchiffré (§ 8), dans un fichier chiffré dont la clé ne passe que par le canal de liaison ; le fichier est supprimé après la reprise.
- **Ce qui a été envoyé avant le chiffrement** (étapes 13c et 13e) reste en clair sur le relais. Une communauté créée avant 13e n'a pas de clé de métadonnées : ses noms restent en clair.
- **La clé de métadonnées est dans le lien** : qui a le lien lit les noms, même sans entrer. Un membre retiré la garde ; on ne la change pas encore.
- **MP restés en NIP-17** : avec qui n'a pas de client MLS, et l'historique d'avant l'étape 13h. Qui vole ma clé (`nsec`) lit ces MP-là, stockés sur les relais. Les MP en MLS (§ 15) ont la confidentialité persistante.
- **Première rencontre** : je trouve la clé d'un contact par l'annuaire de son instance (NIP-05). Une instance malveillante pourrait donner une fausse clé dès le premier contact ; seul le numéro de sécurité, comparé en personne ou en appel, le révèle (§ 14). Si elle change la clé plus tard, l'app avertit. Ce qu'un appareil sait (clés vérifiées, première clé de chaque handle) n'est pas partagé avec mes autres appareils : chacun repart de zéro.
- **État de groupe forgé par un membre** : chaque feuille d'un arbre MLS est liée à la clé Nostr de son propriétaire (§ 13), et un client n'entre que par un `9013` publié par qui en a le droit. Un membre malveillant peut encore publier un arbre de sa façon, mais il n'y met à un autre nom aucun appareil qu'il tienne : au pire, ses propres appareils, ou d'anciens appareils d'un membre (des feuilles qui ont existé, liées par lui), dont il n'a pas les clés. Dans une communauté, le relais tient la liste des membres et des rôles (§ 13) : il peut s'ajouter, mais visiblement.
- **Déni de service** : une instance peut refuser de servir, effacer, retarder. Un membre peut bloquer un groupe MLS avec un commit invalide ; un modérateur le recrée et bannit l'auteur (§ 13).
- **Sauvegardes** : sur Android, les données de l'app ne partent ni dans la sauvegarde Google ni vers un nouveau téléphone (`allowBackup="false"`, règles d'extraction qui excluent tout) : un nouveau téléphone se lie (§ 8). Sur iOS, rien ne l'exclut encore de la sauvegarde iCloud. Sur un ordinateur, les sauvegardes de l'utilisateur copient le dossier de l'app comme le reste.
- **Appareil volé** : la base locale est chiffrée, mais sa clé vient du trousseau, ouvert tant que ma session l'est : un appareil volé déverrouillé, ou dont la session est ouverte, lit tout ce que l'app affiche. Une base d'avant ce chiffrement a été chiffrée à sa place ; des blocs de l'ancienne copie en clair peuvent rester sur le disque tant qu'ils ne sont pas réécrits. Le chiffrement du disque par l'OS reste conseillé (activé par défaut sur Android et iOS, à activer sur un ordinateur).
- **Export de la clé** : un `nsec` donne le compte à qui le trouve. Exporté chiffré (NIP-49, `ncryptsec`), il ne sert à rien sans son mot de passe ; un mot de passe faible reste attaquable hors ligne (scrypt ralentit chaque essai, sans plus).
- **Clé perdue** : sans export ni autre appareil lié, le compte est perdu. Une clé ne se révoque pas : qui vole un `nsec` l'a pour toujours.
- **Métadonnées réseau** : une instance voit les adresses IP de ceux qui s'y connectent, LiveKit aussi.
- **Aperçus de liens** : l'expéditeur lit la page du premier lien de son message en l'envoyant (`protocol.md` § 9) ; le site voit son adresse IP et l'heure, comme s'il l'avait ouverte. Le lecteur, lui, ne contacte le site qu'en cliquant. L'aperçu est ce que l'expéditeur a reçu : un expéditeur malveillant peut écrire le titre qu'il veut, mais pas pour un autre lien que celui de son texte.

