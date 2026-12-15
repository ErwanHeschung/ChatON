---
name: ChatON
description: Messagerie communautaire auto-hébergée. Un chat dans la nuit ; un seul vert, là où il faut agir.
colors:
  surface-frame: "#0b0b17"
  surface-sunken: "#0e0e1c"
  surface-panel: "#111121"
  surface-base: "#141426"
  surface-raised: "#1e1e36"
  surface-hover: "#282845"
  accent: "#3ee07f"
  accent-hover: "#6cf0a0"
  accent-ink: "#04230f"
  accent-text: "#6cf0a0"
  content-primary: "#ededf6"
  content-secondary: "#9d9cb8"
  content-tertiary: "#67667f"
  danger: "#f87171"
  border-subtle: "#22223a"
  border-strong: "#35355a"
typography:
  display:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "6rem"
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: "-0.02em"
  headline:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "1.375rem"
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: "-0.02em"
  title:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "1rem"
    fontWeight: 600
    lineHeight: 1.25
  body:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "0.9375rem"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 500
    lineHeight: 1.25
  caption:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "0.75rem"
    fontWeight: 500
    lineHeight: 1.25
  mono:
    fontFamily: "ui-monospace, SFMono-Regular, Cascadia Mono, Menlo, Consolas, monospace"
    fontSize: "0.875rem"
    fontWeight: 400
rounded:
  sm: "6px"
  md: "8px"
  lg: "12px"
  full: "9999px"
spacing:
  "1": "0.25rem"
  "2": "0.5rem"
  "3": "0.75rem"
  "4": "1rem"
  "5": "1.25rem"
  "6": "1.5rem"
  "8": "2rem"
  "12": "3rem"
components:
  button:
    backgroundColor: "{colors.surface-raised}"
    textColor: "{colors.content-primary}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 1rem"
    height: "2.5rem"
  button-hover:
    backgroundColor: "{colors.surface-hover}"
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.accent-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 1rem"
    height: "2.5rem"
  button-primary-hover:
    backgroundColor: "{colors.accent-hover}"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.content-secondary}"
  button-danger:
    backgroundColor: "transparent"
    textColor: "{colors.danger}"
  input:
    backgroundColor: "{colors.surface-sunken}"
    textColor: "{colors.content-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    padding: "0 0.75rem"
    height: "2.5rem"
  list-row:
    textColor: "{colors.content-secondary}"
    rounded: "{rounded.md}"
    padding: "0.25rem 0.5rem"
    height: "2.5rem"
  list-row-active:
    backgroundColor: "rgb(170 170 220 / 0.12)"
    textColor: "{colors.content-primary}"
  badge:
    backgroundColor: "{colors.surface-raised}"
    textColor: "{colors.content-secondary}"
    typography: "{typography.caption}"
    rounded: "{rounded.sm}"
    padding: "0 0.5rem"
    height: "1.25rem"
  badge-mentions:
    backgroundColor: "{colors.danger}"
    textColor: "{colors.surface-frame}"
    typography: "{typography.caption}"
    rounded: "{rounded.full}"
    padding: "0 0.25rem"
    height: "1.25rem"
  message:
    backgroundColor: "transparent"
    textColor: "{colors.content-primary}"
    typography: "{typography.body}"
    padding: "2px 1rem"
  sheet:
    backgroundColor: "{colors.surface-base}"
    rounded: "{rounded.lg}"
  dialog:
    backgroundColor: "{colors.surface-raised}"
    rounded: "{rounded.lg}"
    padding: "2rem 1.5rem 1.5rem"
---

# Design System : ChatON

Source de vérité du code : `app/src/styles/_tokens.scss` (valeurs), `_base.scss` (éléments), `_components.scss` (classes partagées), plus le composant `app-avatar`. Ce document explique quand utiliser quoi. Si les deux divergent, le code a raison et ce fichier est à mettre à jour.

## Overview

**Étoile du nord : « Nocturne », version sobre.** ChatON, c'est un chaton et « chat on » : un chat éveillé dans la nuit. La nuit est un bleu nuit presque neutre, calme, faite pour discuter longtemps ; la seule lumière est verte, là où il faut agir ou regarder. Le chat est dans la marque, pas dans le décor : un outil pro, sans clin d'œil à chaque écran.

L'identité tient dans peu de motifs de chat, chacun avec un sens :
- **Le logo** : la tête de chat de l'utilisateur (`/chatON-logo.svg`), pleine et blanche, les yeux découpés en sombre : en haut du rail, écran « rien d'ouvert », 404. Le logotype (`/ChatON.svg`, oreilles et moustaches autour de « ChatON ») en haut à gauche de l'accueil, 2,5rem de haut.
- **Le logo en grand** : la même tête de chat, 12 à 18rem, dans la colonne droite de l'accueil à partir de 1024 px. Pas d'autre illustration.
- **Oreilles** : **mon** avatar est découpé en tête de chat (`app-avatar [ears]`, masque SVG, même encombrement que le cercle) : une photo remplit aussi les oreilles. Panneau du compte, mes messages, listes de membres. Les oreilles, c'est moi ; nulle part ailleurs.
- **Pattes** (`app-paw-trail`, icône Lucide `PawPrint`) : seulement l'attente de la création d'invitation et la 404. Les empreintes s'allument une à une, sans bouger si le mouvement est réduit. Les états vides n'en ont pas.
- **Texte** : direct et utile. Un état vide dit ce qui manque et quoi faire (« Ouvrez une conversation, un salon ou une mention depuis la liste à gauche. »). La 404 garde sa phrase (« Must have been the wind. »).

ChatON est un outil qu'on garde ouvert des heures : l'interface s'efface derrière les conversations. La navigation (rail, colonne) est posée sur un **cadre** plus sombre ; la conversation ouverte est une **feuille** arrondie, encastrée dans ce cadre. Une seule famille de caractères (Inter), la hiérarchie par la taille et la graisse ; des surfaces qui se distinguent par leur valeur (plus clair = plus proche) plutôt que par des ombres. Le vert `#3ee07f` est la seule couleur d'accent.

Un réseau fédéré expose des identités qui se ressemblent : `erwan@a.fr` et `erwan@b.fr` sont deux personnes. Dans les listes et les conversations, l'app montre donc un nom simple, et la carte de profil, à un clic de chaque nom, le handle entier qui les distingue.

**Caractéristiques :**
- Sombre par conception (usage prolongé, souvent le soir), pas de thème clair pour l'instant.
- Un seul accent, rare : action principale, sélection, focus.
- Densité moyenne, façon Discord : listes compactes, messages à plat groupés par auteur.
- Références : Discord (rail d'icônes à gauche, préféré explicitement par l'utilisateur ; messages groupés), Linear (« la structure se sent, ne se voit pas », sélection en aplat neutre), Slack (contenu encastré dans un cadre, Activité), Element X (onglets en bas, une liste à la fois sur téléphone). Pas une copie : pas de pastille de sélection Discord.
- Profondeur par la valeur des surfaces ; ombre réservée à ce qui flotte.

## Colors

Nuit bleu nuit, à peine violette, en six paliers ; un vert franc ; un rouge doux pour le danger. Le cadre est uni : une seule couleur de fond autour de la feuille, barre de titre comprise.

### Thèmes
Nocturne est le thème par défaut (`_tokens.scss`). `_themes.scss` ne fait que remplacer des jetons, par attributs sur `<html>` posés par `ThemeService` (réglage par appareil, `localStorage`) : `data-theme` `jour` (clair, même dominante bleu-violet ; `--accent-text` assombri à 55 % pour rester lisible) ou `encre` (noirs OLED) ; `data-accent` `violet`, `rose`, `orange`, `blanc` (neutre : encre sombre sur Jour) ; `data-text` `small`/`large` (taille de base 87,5 % / 112,5 %) ; `data-motion="reduce"`. « Système » suit `prefers-color-scheme`. `data-accent="custom"` : la couleur choisie (`--accent`, `--accent-rgb`, `--accent-ink` noir ou blanc selon sa luminance, posés en ligne), survol et texte mêlés de blanc. Par-dessus, les couleurs de l'utilisateur, par thème (un fond sombre n'a pas de sens sur Jour) : huit jetons (`TOKENS` : cadre, feuille, panneaux, surélevé, champs, texte, texte secondaire, séparateurs) posés en ligne sur `<html>`, toute l'app suivant en direct pendant qu'on tire. Une image de fond, sur l'appareil seulement (data URL réduite à 1920 px, à part dans `chaton.wallpaper`) : `data-wallpaper` la pose sous l'app (`body::before`, et sous les feuilles plein écran des paramètres), le cadre, la feuille et les panneaux deviennent translucides (curseur « Surfaces », 30 à 100 %), flou réglable ; surélevé et champs restent opaques. Conséquence : **aucune couleur brute hors des jetons**, et le texte d'accent passe toujours par `--accent-text`, jamais `--accent`.

### Primary
- **Vert** (#3ee07f) `--accent` : bouton principal (un par écran au plus), focus clavier, anneau de qui parle, anneau de la communauté ouverte dans la bande du téléphone. Texte posé dessus : `--accent-ink` (#04230f, 10:1). `--accent-rgb` pour les transparences (`rgb(var(--accent-rgb) / .3)`).
- **Vert clair** (#6cf0a0) `--accent-hover` / `--accent-text` : survol du bouton principal ; texte vert (mon propre nom dans les messages, icône de la ligne ouverte et de l'entrée de navigation active, onglet actif sur téléphone, liens).
- **Vert voilé** (`rgb(62 224 127 / .14)`) `--accent-subtle` : bascule `.btn-ghost` pressée, onglet actif d'un dialogue, puce de mention, halo des champs au focus. Plus sur les lignes sélectionnées.

### Neutral
- **Cadre** `--surface-frame` : rail des communautés et colonne de navigation, autour de la feuille.
- **Puits** `--surface-sunken` : intérieur des champs, barre de saisie, panneau du compte, clés affichées.
- **Panneau** `--surface-panel` : membres, dans la feuille, un cran sous la conversation.
- **Nuit** `--surface-base` : l'accueil (son champ entier). La feuille (conversation ouverte) garde le fond du cadre : une seule couleur de fond, la bordure dessine la feuille.
- **Nuit levée** `--surface-raised` : boutons, cartes de fichier, dialogues, menus, infobulles, sélecteur d'émojis.
- **Nuit survolée** `--surface-hover` : survol d'un élément levé.
- **Lune** `--content-primary` : texte (15,6:1).
- **Brume** `--content-secondary` : méta, aides, instance d'un handle, placeholders (6,8:1).
- **Ardoise** `--content-tertiary` : désactivé et icônes décoratives seulement (3,3:1, **jamais** pour du petit texte).
- **Bordures** : `--border-subtle` entre colonnes, filets (séparateur de jour, faits de l'accueil) ; `--border-strong` autour des contrôles.
- **États neutres** : `--state-hover` (`rgb(170 170 220 / .07)`) et `--state-active` (`/ .12`), voiles gris-bleu : survol, et aplat de ce qui est ouvert (ligne, entrée du rail).

### Status
- **Corail** `--danger` : erreurs, actions destructrices (6,4:1), compte des mentions (`.badge.mentions`), avec `--danger-subtle` (fond) et `--danger-border`.
- **Présence** : `--presence-online` (ciel, #5ec8f0), `--presence-idle` (ambre, #e5a50a), `--presence-dnd` (le corail), `--presence-offline` (`--content-tertiary`). Jamais de vert : la règle du vert vaut aussi pour « en ligne ».

### Named Rules
**La règle du vert.** Le vert ne décore jamais. S'il n'indique ni l'action principale, ni la sélection, ni le focus, ni « c'est moi », il n'a rien à faire là. Le logo reste blanc, yeux sombres. Les teintes d'identité sautent donc les verts (75 à 165°).

**La règle de l'identité.** Chaque personne et chaque communauté a une teinte, tirée de sa clé (FNV-1a, `identityHue` dans `avatar.ts`) : fond de son avatar (dégradé de la teinte, du clair en haut au sombre en bas) et couleur de son nom dans les messages et de la bannière de son profil (`hsl(var(--hue) var(--identity-name))`, `--identity-banner` : ces jetons ne portent que saturation et luminosité, sinon `--hue` serait figé à la racine). Moi, je reste en vert. La teinte se lit, elle ne remplit jamais une surface.

**La règle de la lumière.** Une lumière froide tombe d'en haut, faiblement : un filet clair sur le bord haut de ce qui est levé (`--light-edge` : boutons, avatars, feuille, ce qui flotte), un voile qui s'éteint en haut de la feuille (`--light-sheet`), un reflet sur le bouton vert (`--light-accent`) qui, survolé, rayonne un peu (`--glow-accent`, ombre décalée vers le bas). Pas de verre, pas de halo centré, pas de texte en dégradé.

**La règle de la sélection sobre.** Survol = `--state-hover`, ouvert = aplat `--state-active` ; le vert ne touche que l'icône (`--accent-text`). Ni dégradé, ni fond vert sur une ligne.

## Typography

**Une seule famille :** Inter variable avec taille optique (`@fontsource-variable/inter`, `opsz.css`), repli `system-ui`. Variantes `cv11` (a à un étage) et `ss01` (chiffres ouverts). Tout : messages, listes, boutons, champs, titres. `--font-display` existe encore mais vaut `--font-sans`.
**Titres :** `h1` et `h2` en 600, resserrés (-0,02em) : nom de la communauté, titre de la conversation, intro, dialogues.
**Mono :** pile système (`ui-monospace`…) pour les clés, codes et invitations.

**Caractère :** une sans neutre et lisible, qui porte titres, boutons, données et messages sans changer de voix.

### Hierarchy
Échelle fixe en rem (ratio ~1,2), pas de taille fluide : `--text-xs` 12, `--text-sm` 14, `--text-body` 15, `--text-md` 16, `--text-lg` 18, `--text-xl` 22, `--text-2xl` 28, `--text-display` 96 px.
- **Display** (600, 6rem) : le « 404 », rien d'autre dans l'app.
- **Titre de l'accueil** (600, `clamp(2.5rem, 6vw, 4.5rem)`, interligne 1,02, -0,035em) : « Your communities. Your keys. », propre à l'accueil.
- **Intro** (600, 1,75rem) : le nom du salon en tête d'historique, sous une tuile `#`.
- **Headline** (600, 1,375rem) : titre de dialogue (`h2`).
- **Title** (600, 1rem) : nom de la communauté, titre de la conversation dans l'en-tête, « Activité ».
- **Body** (400, 0,9375rem, 1,45) : messages (75ch au plus), lignes de liste.
- **Label** (500, 0,875rem) : boutons, labels, champs de la colonne.
- **Auteur** (600, body) : nom au-dessus d'un groupe de messages.
- **Section** (`.section-label`, 600, 0,75rem, casse de phrase, sans interlettrage) : « Salons », « Membres — 3 », nom d'une catégorie.
- **Caption** (500, 0,75rem) : badges, heure, séparateur de jour.

### Named Rules
**La règle du handle.** Partout, le nom affiché, sinon le pseudo sans @ (`lea`) : `peerName` dans `Dm.model.ts`, `dm.label()`. Le handle entier n'apparaît que sur la carte de profil (`@pseudo` puis `@instance` en `--content-secondary`, `splitHandle`), dans mes paramètres, et là où on le tape : mentions et autocomplétion (`dm.handle()`).

## Layout

- **Grille de 4 px** : `--space-1` (4) à `--space-12` (48). Petit écart dans un groupe (`--space-1`/`-2`), grand entre les groupes (`--space-4`/`-6`).
- **Coquille de chat** (`chat.layout`) : `rail` (`--rail-width`, 4,5rem, icônes seules à toute largeur desktop) | `sidebar` (`--sidebar-width`, 16rem) | feuille, hauteur `100dvh`, sur `--surface-frame`. La feuille a une marge `--space-2`, un rayon lg et une bordure `--border-subtle` ; elle contient l'en-tête (`--header-height`, 3rem), la conversation et les membres (`--members-width`, 15rem). Le haut de la colonne (nom de la communauté ou recherche) s'aligne sur l'en-tête de la feuille.
- **Ce qui est ouvert** : `ShellService` (`core/services`) tient la conversation ouverte (pour l'en-tête, l'intro, le placeholder), `chatOpen` (téléphone) et `members` (panneau affiché, par défaut à partir de 1024 px, là où il ne recouvre pas la conversation). Rien d'ouvert (`idle`) : pas de membres, l'en-tête garde sa place sans se voir, la feuille montre le logo et une phrase.
- **Accueil de l'app** : la route par défaut est **Activité** (`/chat/activity`) : mentions, salons non lus et MP non lus, groupés par communauté (avatar `xs` carré + nom en `.section-label`), les MP en tête.
- **Listes** : lignes de 32 à 40 px, 2 px entre elles, `--space-2` de marge intérieure ; regroupées sous des `.section-label`.
- **Messages** : à plat, avatar 40 px + texte, puis la pièce jointe. Une image s'affiche seule (Enregistrer dans la barre d'actions au survol) ; un autre fichier, en carte. Heure seule : le séparateur donne le jour. Un message du même auteur à moins de 7 min, le même jour, continue le groupe (ni avatar ni nom, heure au survol dans la gouttière). `--space-4` avant chaque groupe. Mon nom en `--accent-text`. Séparateur de jour : le jour au milieu d'un filet `--border-subtle`. Intro en tête de l'historique. Liste ancrée en bas (`column-reverse`).
- **Téléphone (< 768)** : une vue à la fois. Pas de rail : quatre onglets en bas (`--tabbar-height`, 3,5rem + zone sûre) : Activité, Communautés, Messages, Moi (Moi ouvre les paramètres ; mon panneau ne garde que la barre de voix). Sur l'onglet Communautés, une bande horizontale de tuiles au-dessus des salons. Un tap sur un salon ou une conversation ouvre la feuille en plein écran, avec ← dans l'en-tête, sans onglets.
- **Tablette (< 1024)** : les membres glissent par-dessus la conversation, avec un voile ; un tap sur le voile les ferme.
- **Tailles de contrôle** : `--control-sm` 32, `--control-md` 40, `--control-lg` 48 ; avatars 32 / 40 / 48.
- **Points de rupture** (`_variables.scss`) : 640, 768, 1024, 1280.

## Elevation & Depth

Profondeur par la valeur : plus une surface est claire, plus elle est proche (cadre → panneau → feuille → nuit levée), et par le filet de lumière de leur bord haut (`--light-edge`). Pas d'ombre portée au repos. Une seule, `--shadow-popover` (filet clair, puis `0 12px 32px rgb(0 0 0 / .45), 0 2px 8px rgb(0 0 0 / .3)`), pour ce qui flotte au-dessus de l'app : dialogues, menus, infobulles, barre d'actions d'un message, panneau des membres en tablette, sélecteur d'émojis. Le fond des dialogues est `--surface-overlay`.

### Named Rules
**La règle du plat au repos.** Si ça ne flotte pas, ça n'a pas d'ombre.

## Shapes

- `--radius-sm` (6 px) : badges, petits boutons.
- `--radius-md` (8 px) : boutons, champs, lignes, entrées du rail, tuiles de communauté.
- `--radius-lg` (12 px) : la feuille, dialogues, barre de saisie, groupes de réglages.
- `--radius-full` : avatars de personnes, pastille « chiffré ».
- Une personne est **ronde**, une communauté est **carrée** (`app-avatar shape="square"`).
- Bordures d'un pixel, jamais de bordure colorée épaisse sur un côté.

## Mouvement

Vif mais court (120 à 320 ms), et seulement à l'apparition : ce qui se ferme part tout de suite, l'action suivante n'attend jamais. Durées : `--duration-fast` (120), `--duration-base` (200), `--duration-slow` (320). Courbes : `--ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) pour entrer, `--ease-spring` (`linear()`, dépasse de 8 % puis se pose) pour ce qui répond au doigt ou atterrit. Gestes, définis une fois (`styles/_animations.scss`) :

- `pop-in` (fondu, zoom de 0,96, 4 px) : ce qui sort d'un déclencheur. Menus (`--duration-fast`), carte de profil, sélecteur d'émojis, dialogues (`--duration-base`). `transform-origin` du côté du déclencheur.
- `rise-in` (fondu, `--rise`, 6 px par défaut) : le contenu qui change sur place. Section des paramètres, liste de la colonne quand on change de section, message frais (moins de 10 s : 0,75 rem, au ressort). L'historique ne fait que s'éclairer (`fade-in`).
- `pop` (de 0,4 au ressort) : ce qui apparaît pour compter ou signaler. Badges, point non lu, réaction ajoutée.
- `slide-in` (fondu, 1,5 rem, côté donné par `--slide`) : les panneaux, depuis le côté où ils vivent. Membres depuis la droite ; sur téléphone, on avance depuis la droite et on revient depuis la gauche.

Appui : ce qu'on touche s'enfonce en `--duration-fast` et revient au ressort (`.btn` 0,96, entrées du rail 0,92, réactions 0,88, onglets du téléphone 0,9). L'onglet ouvert du téléphone fait pousser une pastille `--state-active` derrière son icône. L'interrupteur glisse au ressort. Survols : couleur en `--duration-fast`. Redimensionner : la colonne fond entre 768 et 1280 px (`--sidebar-width`), le sujet d'un salon se coupe avant son nom, le panneau des membres s'ouvre ou se ferme en passant 1024 px. `prefers-reduced-motion` coupe tout (`_base.scss`).

## Sons

Une seule famille : des notes de synthé rondes et pétillantes, sèches et très courtes. Le chat est dans le geste, pas dans le timbre : les sons glissent vers le haut à la fin, comme le « mrr-rp » d'un chat qui vous accueille. Aucune voix de chat.

- **Alertes** : message (une note qui remonte), mention (deux notes qui remontent), appel entrant (petite mélodie en boucle), quelqu'un arrive (monte) ou part (descend).
- **Retours** : j'entre (arpège qui monte) ou je sors d'un salon (qui descend), micro (une note) et casque (deux notes), coupés vers le bas, rétablis vers le haut, partage d'écran, tonalité pendant que mon appel sonne chez l'autre.

Règles : rien pour la conversation ou le salon que je regarde, rien pour une demande de message ni un message modifié. « Ne pas déranger » coupe les alertes, pas les retours. Courts (0,7 s au plus hors boucles) et bas (RMS entre -32 et -23 dB, crête à -3 dB au plus ; les retours plus bas que les alertes). Un interrupteur dans Notifications les coupe tous. Fichiers dans `app/public/sounds/` (WAV 32 kHz mono), générés par ElevenLabs (effets sonores, forfait payant pour la licence commerciale) puis coupés, fondus et mis à niveau. `/design` les fait tous écouter.

## Components

### Buttons (`.btn`)
- `.btn` : secondaire (nuit levée, bordure forte). Le choix par défaut.
- `.btn-primary` : vert, **un par vue** (Créer, S'inscrire, Se connecter, Lier).
- `.btn-ghost` : sans fond, pour les actions d'en-tête et les bascules (`aria-pressed="true"` = actif, en vert voilé).
- `.btn-danger` : contour corail (Quitter, Se déconnecter).
- Tailles `.btn-sm` (32) et `.btn-lg` (48) ; `.btn-icon` le rend carré. Une icône seule a toujours un `title`.
- `:disabled` : opacité .45.

### Text buttons (`.link`)
Action discrète dans une ligne de méta (Supprimer, Enregistrer, Nommer modérateur). `.link.danger` pour le destructif.

### Inputs
Les `input` et `textarea` sont stylés sans classe : puits, bordure forte, rayon md, halo vert au focus, `.input-error` ou `aria-invalid="true"` en corail. `.field` empile label, champ et `.hint` / `.error`. La barre de saisie du chat dessine elle-même le cadre et dépouille son champ.

### Contrôles maison
Aucun contrôle natif : pas de `<select>`, pas de `type="date"`, `type="time"` ni `type="color"`, pas de curseur non redessiné, pas d'infobulle ni de menu contextuel du système. Leur rendu change d'un webview à l'autre (WebKitGTK, WKWebView, WebView2) et jure avec le reste.

- **Liste (`app-select`, `app-option`)** : `<app-select [(value)]>` avec des `<app-option value="…">Libellé</app-option>`. Le déclencheur `.select` a l'allure d'un champ, avec un chevron ; le panneau `.select-panel` est un menu (CDK overlay) qui s'ouvre dessous, ou dessus faute de place. Clavier : flèches, Entrée, Espace, Échap, Début et Fin, et la recherche en tapant les premières lettres. `id` et `aria-label` passent au bouton, donc `<label for>` marche.
- **Date et heure (`app-date-time`)** : valeur locale `AAAA-MM-JJTHH:mm`, ou vide. Calendrier du mois (semaine qui commence le lundi, sauf en anglais américain), puis l'heure et les minutes (par pas de 5) en `app-select`. `[clearable]` ajoute « Effacer ». `nextHour()` donne une valeur par défaut.
- **Case à cocher** : `input[type=checkbox]` dessiné par la feuille de style (1,125rem, rayon sm, coche en masque SVG, vert une fois cochée), dans un `label.check-row`. Pour un réglage qui s'applique tout de suite, c'est `.switch` ; pour un choix dans un formulaire, c'est la case.
- **Lecteur audio (`app-audio-player`)** : messages vocaux et fichiers son. Pilule `--surface-raised` : bouton rond vert lecture/pause, barre (un `input[type=range]` redessiné, partie lue en vert), durée puis temps écoulé en chiffres tabulaires. Un seul son joue à la fois. Le son est décodé pour mesurer sa durée ; si celle du lecteur diffère (WebM de MediaRecorder dans WebKit, sans index : durée fausse, déplacement impossible), le lecteur joue une copie WAV du son décodé. La barre suit le son à chaque image et ne bouge plus pendant qu'on la tire.
- **Curseur (`.slider`)** : `input[type=range]` redessiné. Piste de 4 px, partie faite en accent jusqu'à `--progress` (un pourcentage), le reste en `--border-strong` ; pouce de 12 px en `--content-primary`. `--track` remplace toute la piste (l'arc-en-ciel de la teinte).
- **Couleur (`app-color-picker`)** : `[(value)]` en `#rrggbb`, mis à jour en direct pendant qu'on tire. Un carré saturation × luminosité (flèches au clavier, Maj pour le pas fin), un `.slider` de teinte, le code hexadécimal en mono à côté d'un aperçu. S'ouvre en place sous ce qu'on règle, pas en surcouche. Une pastille qui n'a pas encore de couleur est un arc-en-ciel conique.
- **Nombres et recherche** : sans flèches ni croix du système.
- **Infobulles** : tout attribut `title` passe à l'infobulle de l'app au survol à la souris (`Tooltips`, un seul overlay). Le `title` devient `data-tip`, et sert d'`aria-label` quand l'élément n'a pas de texte. `appTooltip` / `appTooltipSide` quand le texte ou le côté doit être choisi. Rien au toucher.
- **Menu contextuel** : celui du système est coupé dans l'app compilée, sauf dans un champ ou sur du texte sélectionné (copier, coller).

En dev, `/design` montre tous ces composants sur une page : c'est là qu'on regarde un changement de style avant de le répandre.

### Navigation (`.list-row`)
Salons, conversations, membres, Activité. En `<button>` elle devient interactive : survol `--state-hover`, `aria-current="true"` en aplat `--state-active`, texte `--content-primary` en 500, icône en `--accent-text`. En `<div>` ou `<li>`, c'est une simple ligne.

### Section label (`.section-label`)
Nomme un groupe de lignes (« Salons », « Admins — 1 »), en casse de phrase, avec au besoin un `.btn-ghost.btn-icon.btn-sm` à droite (+ salon, + groupe, + personnes). Ce n'est pas un titre de page.

### Salons (`app-server-channels`)
D'abord les salons sans catégorie sous « Salons », puis chaque catégorie : son nom en casse de phrase avec un chevron, repliable (sur l'appareil seulement ; replié, on voit encore le salon ouvert et le salon vocal où je suis). Avec `manage_channels`, des actions en `.btn-ghost.btn-icon.btn-sm` qui n'apparaissent qu'au survol ou au focus de leur ligne (toujours sur écran tactile) : « + » et engrenage sur une catégorie, engrenage au bout d'un salon. On réordonne en glissant un salon, d'une catégorie à l'autre aussi (CDK drag-drop ; au toucher, après un appui de 300 ms) : l'ordre s'affiche tout de suite et part au relais. Un salon vocal limité affiche « présents/places » en `--content-secondary`, chiffres tabulaires ; un salon privé, un petit cadenas (Lucide `Lock`, 12 px) après son nom. L'engrenage (`manage_channels` ou `manage_roles`) ouvre `ChannelDialog`, qui sert aussi aux catégories : onglet Général (nom, sujet, mode lent ou places, suppression confirmée en place) et onglet Permissions (interrupteur « Salon privé », puis pour la cible choisie, `@everyone`, un rôle ou un membre, chaque permission du salon en trois états Refuser / Hériter / Autoriser : corail, neutre, vert ; une cible ou une permission hors de ma portée est grisée). Les libellés des permissions viennent de `servers/permissions.ts`, partagé avec l'éditeur de rôles.

### Menu (`.menu`, `.menu-item`)
Avec `CdkMenu` : actions de la communauté (Inviter : `InviteDialog` crée tout de suite un lien de 7 jours sans limite, à copier ; dessous, séparés par un filet, « Expire après » et « Utilisations » avec « Nouveau lien » ; Créer une catégorie, Paramètres de la communauté, Quitter), chacune selon sa permission. Nuit levée, ombre popover ; `.menu-item.danger` pour le destructif. Un élément de menu ferme toujours le menu : une confirmation passe par un dialogue (`LeaveDialog`).

### Rail (`app-community-rail`)
Un rail d'icônes à gauche, façon Discord, à toutes les largeurs desktop (l'utilisateur le préfère à une colonne libellée). De haut en bas : le logo (`/chatON-logo.svg`, 28 px), puis Activité (`Bell`), Messages privés (`MessageCircle`), Réseau (`Globe`), puis « + » (créer ou rejoindre) et les communautés en tuiles carrées (avatar `sm` à 2,25rem). Entrées de `--control-lg`, rayon md ; survol `--state-hover`, active (`aria-current="page"`) en aplat `--state-active`, icône `--accent-text` ; l'image d'une tuile n'est jamais recouverte. Au coin haut-droit : `.badge.mentions` (mentions, ou somme Activité) ou un point blanc de 8 px (non-lu sans mention), cerné de 2 px de cadre. Les noms : infobulle à droite et `.sr-only`. Sur téléphone, le rail devient les onglets du bas et la bande des communautés (tuile ouverte : anneau intérieur vert de 2 px).

### Barre de titre (`app-titlebar`)
Desktop seulement : les décorations natives sont désactivées (`decorations: false`), l'app dessine ses propres contrôles. Transparente, elle flotte au-dessus de la page (au-dessus des dialogues aussi) ; les layouts réservent `--titlebar-height` en `padding-top` (0 sans barre, ce qui laisse téléphone et navigateur intacts), leur fond passe donc dessous ; tout le vide sert à déplacer la fenêtre (double-clic : agrandir). À droite, Réduire, Agrandir, Fermer en `.btn-ghost.btn-icon.btn-sm` (Lucide `Minus`, `Square`, `X`) ; Fermer survole en corail.

### En-tête de conversation (`app-chat-header`)
`#` + nom pour un salon, puis son sujet après un filet, coupé en premier (masqué sur téléphone) ; avatar + handle + pastille « Chiffré de bout en bout » (cadenas vert) pour un MP ; nom + nombre de personnes pour un groupe. À droite, bascule des membres (`aria-pressed`). ← sur téléphone.

### Nom affiché
Seul, en poids normal du contexte : `Léa 🐈`. Sans nom affiché, le pseudo (`lea`). Sur la carte de profil, le nom en grand et le handle en dessous, plus petit. Réglé dans Paramètres → Profil.

### Messages (`app-chat-bubble`)
Pas de bulle. Survol = `--state-hover` sur toute la ligne, barre d'actions flottante en haut à droite (supprimer, confirmation au second clic). Fichiers en carte levée, images rayon md.

### Sélecteur d'émojis (`app-emoji-select`)
Émojis **Twemoji** (dépôt officiel maintenu `jdecked/twemoji`), en images SVG servies par l'app : `scripts/twemoji.mjs` les récupère avant `start` et `build` (tag épinglé et sha256) dans `public/twemoji`, non versionné. Pas de CDN (CSP, vie privée, hors ligne). Même dessin sur tous les systèmes. Dans les messages, `EmojiTextPipe` (`@twemoji/parser`) découpe le texte et remplace chaque émoji par son image (taille d'un glyphe, `alt` = l'émoji) ; le champ de saisie, lui, garde l'émoji du système. Le sélecteur ne propose que ce que Twemoji dessine. Noms et recherche dans la langue de l'app (`emojibase-data` fr/en, chargé à la première ouverture). Recherche en tête, onglets en icônes Lucide (jamais un émoji comme icône) qui suivent le défilement, sections sous des `.section-label` collants, aperçu du survol en pied. Un clic insère au curseur ; le sélecteur reste ouvert (dehors ou Échap le ferment). Crédit Twemoji (CC BY 4.0) dans les paramètres du compte.

### Paramètres (`app-settings`)
Plein écran, pas une modale : la grammaire de la coquille. Les sections (Profil, Compte et clé, Appareils, Notifications sur Android, Préférences, Apparence, À propos) en `.list-row` à la place du rail et de la colonne, la section ouverte dans une feuille. Fermeture par ✕ (avec `Esc` en `kbd`) ou Échap ; les contrôles de fenêtre restent au-dessus. Chaque réglage est une ligne dans un groupe (`--surface-panel`, bordure subtile, rayon lg) : ce que c'est et pourquoi à gauche, l'action à droite ; `.stack` quand l'action prend la largeur (clé secrète, code de liaison). La déconnexion vit dans un groupe à bordure corail, confirmation en place. Téléphone : la liste, puis une section avec ←. Entrée en fondu et léger zoom ; chaque section monte en place quand on la choisit. `ShellService.settings` l'ouvre.

### Paramètres de la communauté (`app-server-settings`)
La même grammaire que les paramètres du compte (feuille plein écran, `settings.scss`), sections selon les permissions : Vue d'ensemble, Rôles, Membres, Invitations, Bans, Journal, Propriété. Invitations : une ligne par code encore valable (code en mono, « Par X · 7/10 utilisations · jusqu'au … »), « Copier » et « Révoquer » en corail pour les miennes, ou toutes avec `manage_invites` ; sur téléphone les boutons passent dessous. Bans : une ligne par ban (carte, raison entre guillemets, qui et quand, « Lever le ban »). Journal : une phrase par action (« X a banni Y »), la raison dessous, l'heure à droite en chiffres tabulaires ; sur téléphone l'heure passe dessous. Dates et durées toujours dans la langue de l'app (`LOCALE_ID`, `DurationPipe`), jamais celle du navigateur. Rôles : la liste à gauche (pastille de couleur, ↑↓ au survol), l'éditeur à droite (nom, pastilles de couleur, interrupteurs `.switch` pour « Afficher à part », « Mentionnable » et chaque permission) ; une barre collante « Modifications non enregistrées » tant que le brouillon diffère. Les couleurs de rôle sont une palette fixe (`ROLE_COLORS`), lisibles sur le cadre, jamais le vert d'accent. Un rôle à mon niveau ou au-dessus se lit sans se modifier. `ShellService.serverSettings` l'ouvre.

### Carte de profil (`app-profile-card`)
Bannière au format 8:3 (`aspect-ratio`, les calques s'y alignent à toute largeur), avatar `2xl` (`--avatar-2xl`) à moitié dessus, nom puis handle (l'instance en `--content-secondary`), bio en `--text-sm` (`pre-wrap`, 190 caractères et 6 lignes au plus). Sans image ni couleurs, la bannière prend la teinte de l'avatar. `mine` : oreilles ; `editable` (paramètres) : l'avatar devient le bouton pour changer de photo (appareil photo au survol).

Personnalisation (`spec/protocol.md` § 3) : deux couleurs, mêlées à 30 % dans `--surface-panel` pour le fond de la carte (le texte garde son contraste dans tout thème), pures dans la bannière sans image ; elles ne changent jamais la teinte de l'avatar, qui vient de la clé (sinon on imiterait la couleur d'un autre). Une image en calque (centre et largeur en largeurs de carte, `cqw`, rotation, opacité ; une seule, plusieurs feraient vite un fouillis), **au-dessus de la bannière, toujours sous l'avatar et le texte**, même pendant qu'on la place : une image ne cache ni ne dessine une photo ou un handle. Toutes sur l'instance de la personne, affichées par `MediaService.picture`.

Éditeur (`app-profile-editor`, Paramètres → Profil) : réglages à gauche, aperçu collant à droite (20 rem, la largeur de la carte ouverte ; dessus sous 40 rem de conteneur). L'image se glisse dans l'aperçu ; taille, rotation et opacité en curseurs sous sa ligne. Un brouillon, comme les rôles : une barre collante « Modifications pas encore enregistrées » avec Annuler et Enregistrer. Les images partent sur l'instance dès qu'on les choisit.

Cliquer sur quelqu'un (membre du panneau, avatar ou nom d'un auteur de message) ouvre sa carte à côté (directive `appProfile`, `app-profile-popover`) : « Envoyer un message » ouvre le MP, « Modifier le profil » sur la sienne ouvre les paramètres. Clic dehors ou Échap ferme, le focus revient au déclencheur.

### Voix (`app-voice-bar`, `app-call-banner`)
Tout l'audio est dans core ; l'UI affiche l'état (`VoiceStore`, événement `voice`).
- **Salon vocal** : ligne `.list-row` avec l'icône Lucide `Volume2` ; un clic rejoint (pas de conversation ouverte). `aria-current` sur le salon où je suis : icône et nom verts, **sans** le fond du salon ouvert (une seule ligne « ouverte » à la fois). Dessous, en retrait, les présents (`app-user-card` dans un `.list-row`, carte de profil au clic, mes oreilles) : en direct quand j'y suis, sinon d'après le relais (39004), donc visibles sans rejoindre. Qui parle : anneau vert de 2 px détaché par 2 px de cadre, comme le rail, autour de l'avatar (pas dessus : le masque des oreilles le couperait). L'anneau tient `--speaking-hold` (300 ms) après la dernière syllabe, pour ne pas clignoter.
- **Création** : l'admin choisit Texte ou Vocal (deux `.btn-ghost` `aria-pressed`) si l'instance a la voix.
- **Barre de voix** : au-dessus de mon compte, même puits, tant que je suis dans un salon ou un appel. Sur téléphone, elle reste sous la conversation ouverte (sans mon compte) : couper le micro et raccrocher ne sont jamais hors d'atteinte. Dans un appel, « Ça sonne… » tant que personne n'a rejoint, puis les autres en avatars sm, anneau compris. « Voix connectée » en `--accent-text` (c'est moi, en direct : la règle du vert), le lieu en dessous, cadenas si chiffré, « Écoute seule » sans micro. Micro, casque, raccrocher (« Raccrocher » dans un appel, « Quitter le vocal » dans un salon) en `.btn-ghost.btn-icon.btn-sm` ; coupé = corail voilé (un avertissement, pas une sélection), et le micro l'est aussi en sourdine ; raccrocher survole en corail. Erreur : ce qui ne va pas et quoi faire, Réessayer si ça peut marcher. Monte en place (`rise-in`).
- **Scène** (`app-call-stage`) : en haut de la conversation de l'appel, ou de la communauté du salon vocal où je suis, sur `--surface-panel` (au plus la moitié de la feuille, la conversation continue dessous). Le salon (Lucide `Volume2`), « Chiffré de bout en bout » avec le cadenas, puis la durée (chiffres tabulaires, comme un téléphone : 4:07) ou « Ça sonne… ». Une tuile par personne, moi d'abord : avatar xl, anneau de parole de 3 px, nom dessous ; mon micro coupé en pastille corail. Les appelés pas encore là sont voilés, leur anneau respire tant que ça sonne. Dessous, les commandes en `.btn.btn-icon.btn-lg` rondes : coupé en corail, partage actif en vert, et raccrocher plein corail, le seul bouton rouge. Qui partage son écran porte « En direct » au bas de son avatar et, sauf moi, un bouton Regarder sous son nom. Répondre à un appel ouvre sa conversation, donc sa scène.
- **Appel entrant** : carte flottante en haut au centre, 20rem (nuit levée, ombre popover, `pop-in`, `--z-call` au-dessus des dialogues) : l'avatar xl de l'appelant, son anneau qui respire (`calling`, comme un appelé sur la scène), son nom en `--text-lg` et son instance en `--content-secondary`, puis qui appelle (le nom du groupe, sinon les autres appelés), Refuser (`.btn-danger`) et Répondre (`.btn-primary`), et « Répondre vous fera quitter le vocal en cours » si j'y suis. `alertdialog` nommé par son texte ; elle prend le focus (elle-même, pas un bouton : une frappe destinée au message ne doit pas décrocher), Échap refuse, le focus revient où il était. Elle part d'elle-même au bout de 60 s ou si l'appelant raccroche.
- **Partage d'écran** (`app-screen-picker`, `app-screen-stage`) : bouton `ScreenShare` dans la barre de voix, absent là où on ne peut pas partager (Android) ; actif = vert voilé (c'est allumé, pas coupé), « Vous partagez votre écran » en `--accent-text` sous la barre. Choix de l'écran ou de la fenêtre dans un dialogue : des tuiles en grille (aperçu 16:9 dans un puits, le nom dessous, survol comme une ligne), groupées Écrans / Fenêtres ; sous Wayland et macOS, c'est l'OS qui demande. Qui partage porte un `.badge.badge-accent` « En direct » dans le salon (un clic regarde, le mien aussi : je vois ce que voient les autres) ; « Vous partagez votre écran » a son lien Voir / Masquer ; la barre propose « Regarder l'écran de @x ». Regarder remplace le fil par la scène : « En direct » + handle, Plein écran (natif, double-clic aussi), Retour à la conversation ; l'image tient dans un puits, sans déformation. Un seul écran regardé à la fois.
- **Dans un MP** : bouton téléphone dans l'en-tête ; les appels sont des notes centrées dans le fil : « @pseudo@instance a lancé un appel » (« Vous avez lancé un appel » pour moi), « Appel terminé · 4:07 » (de l'invitation à la fin, quand les deux sont là). Un appel en cours a son téléphone vert et un vrai bouton `.btn.btn-sm` Rejoindre. Pendant que j'y suis, le bouton téléphone de l'en-tête devient une pastille verte avec la durée.

### Modération (`app-users-list`, `ModerateDialog`)
Chaque membre que je peux modérer a un menu : bouton « ⋯ » au survol ou au focus (toujours sur écran tactile), ou clic droit sur la ligne. Dedans, selon mes permissions : Nommer ou retirer modérateur, Exclure temporairement… (ou Lever l'exclusion), puis en corail Retirer… et Bannir…. Les points de suspension annoncent `ModerateDialog` : ce qui arrive à la personne en une phrase, la durée pour une exclusion (1 min à 1 semaine), une raison facultative gardée au journal ; bouton corail pour retirer ou bannir, vert pour exclure. Un membre exclu porte une petite horloge (Lucide `Clock`, `--content-secondary`) avec la fin en infobulle. Exclu moi-même, la barre de saisie laisse place à un bandeau levé « Exclusion temporaire jusqu'au … : vous pouvez lire, pas écrire », qui disparaît seul à l'échéance.

### Modération vocale (`app-server-channels`)
Sous un salon vocal, chaque personne que je peux modérer (`mute_members` ou `move_members` dans ce salon, jamais moi) a le même menu « ⋯ » au survol ou clic droit : Rendre muet pour tous / Rendre la parole, Rendre sourd / Rendre l'écoute, Déplacer vers ▸ (sous-menu des autres salons vocaux, à côté de l'élément, ou dessous sur téléphone), puis en corail Déconnecter. Pas de dialogue : chaque action se défait d'un clic, sauf Déconnecter, qui laisse revenir. Une personne rendue muette ou sourde porte `MicOff` ou `HeadphoneOff` en `--content-secondary`, avec l'explication en infobulle, visible de tous les membres, même hors du salon.

### Réponses, réactions, épingles (`app-chat-bubble`, `app-chat-header`)
- **Barre d'outils du message** (au survol ou au focus, en haut à droite de la ligne) : Réagir (`SmilePlus`, ouvre `app-emoji-select` sous le bouton), Répondre (`Reply`), Épingler / Désépingler (`Pin`, `PinOff`, avec `manage_messages`), puis Supprimer. Chaque bouton n'apparaît qu'avec la permission du salon, et rien pendant une exclusion temporaire.
- **Réponse** : au-dessus du message, une ligne discrète en `--text-sm` `--content-secondary` sur toute la largeur : flèche, auteur du parent en `--content-primary`, extrait sur une ligne avec points de suspension ; « Message supprimé » en italique si le parent n'est plus là. Une réponse ouvre toujours un nouveau groupe (avatar et nom). En écrivant, une languette `--surface-raised` collée au-dessus du compositeur : « Réponse à **nom** » et une croix pour annuler.
- **Réactions** : sous le message, une pastille `--radius-full` par emoji, dans l'ordre d'arrivée : emoji Twemoji et nombre en chiffres tabulaires. La mienne a le bord `--accent` (`aria-pressed`) ; un clic ajoute ou retire la mienne. Sans `add_reactions`, les pastilles se lisent mais ne se cliquent pas.
- **Épingles** : une petite punaise `--content-secondary` après l'heure d'un message épinglé (qui ouvre aussi un nouveau groupe). Dans l'en-tête d'un salon, une punaise ouvre un popover `--surface-raised` « Messages épinglés », du plus récent au plus ancien, avec Désépingler pour la modération. Vide : une phrase dit qui épingle et comment.

### Mentions, non-lus, notifications (`app-chat-bar`, `app-server-channels`, `app-community-rail`)
- **Autocomplétion** : `@` dans le compositeur d'un salon ouvre au-dessus de la barre une liste `--surface-raised` (8 au plus) : les membres (avatar, nom affiché, handle en `--content-secondary` s'il diffère), les rôles qu'on peut mentionner (pastille de leur couleur ; tous avec `mention_everyone`, sinon les `mentionable`), puis `@everyone` (icône `AtSign`, « tout le monde ici ») avec `mention_everyone`. ↑↓ choisit, Entrée ou Tab insère le handle complet (`@lea@miaou.fr`, la règle du handle) ou `@Nom du rôle`, Échap ferme. Pas de liste en MP.
- **Dans le message** : chaque mention est une puce `--accent-subtle` en `--accent-text` (le vert, c'est moi et les miens). Un message qui me mentionne a la ligne teintée `--accent-subtle` avec une barre `--accent` de 2 px à gauche.
- **Non-lus** : un salon non lu passe en `--content-primary` gras, avec un point `--content-primary` de 8 px au bout de la ligne ; s'il me mentionne, `.badge.mentions` (pilule corail, chiffre `--surface-frame`, chiffres tabulaires) prend la place du point. Dans le rail, les mêmes au coin de la tuile. Le nombre seul se voit ; « 2 mentions » se lit (`.sr-only`).
- **Notifications** : dans le menu de la communauté, un groupe « Notifications » entre deux filets : Tous les messages, Mentions seulement (par défaut), Rien, une coche devant le choix. Réglé pour cet appareil. L'alerte bureau dit qui, puis `#salon · communauté` et le texte.

### Présence (`app-status-dot`, `app-user-panel`)
- **Pastille** : au coin bas-droit de l'avatar, découpée dans le fond de son parent (`--dot-cut` : `--surface-frame` dans la barre latérale et l'en-tête, `--surface-panel` dans les membres et la carte de profil, `--surface-sunken` dans mon panneau). Une forme par statut, pas seulement une couleur : en ligne un disque, absent un croissant, ne pas déranger un disque barré, hors ligne et invisible un anneau. Elle porte son libellé (`aria-label`, infobulle). 40 % de l'avatar (au moins 10 px), 24 % sur la carte de profil.
- **Où** : conversations à deux dans la liste des MP, en-tête d'une conversation à deux (avec le statut en toutes lettres en `--content-secondary`), liste des membres, carte de profil, mon panneau. Pas sur les groupes, ni dans les salons vocaux (on y voit déjà qui parle).
- **Mon statut** : ma carte, en bas de la barre latérale, est un bouton qui ouvre un `.menu` au-dessus : En ligne, Absent, Ne pas déranger (« Aucune notification, sur aucun de vos appareils »), Invisible (« Vous apparaissez hors ligne »), la pastille devant, une coche verte au bout du choix. Partagé par tous mes appareils. Absent de lui-même après 10 minutes sans activité ou l'app cachée, de retour au premier geste.

### Demandes et blocages (`app-request-banner`)
- **Qui est qui** (`app-safety-number`, `app-key-banner`) : dans la carte de profil d'un autre, un bouton fantôme « Numéro de sécurité » montre 12 groupes de 5 chiffres (`--font-mono`, chiffres tabulaires, 4 par ligne) et une consigne en `--text-xs` ; puis « Marquer comme vérifié ». Vérifié : un `.badge.badge-accent` avec `ShieldCheck`. Si la clé d'un handle change, un bandeau au-dessus du champ de saisie, comme celui des demandes (`ShieldAlert`), dit « Léa a une nouvelle clé » et propose « Accepter la nouvelle clé » ; le numéro se compare dans le bandeau même.
- **Demandes de message** : sous les MP, une `.section-label` repliable (`<details>`, chevron qui tourne, fermée par défaut) avec le nombre en `.badge`. Une demande ne notifie pas et ne sonne pas : elle attend.
- **Bandeau de demande** : au-dessus du compositeur, carte `--surface-raised` à bord `--border-subtle`, bouclier `ShieldAlert` en `--accent-text`. Le nom (la règle du handle ; l'instance d'ailleurs se lit sur « Bloquer <instance> » et sur le profil), « veut vous écrire… répondez pour accepter ». « Bloquer » en `.btn-danger.btn-sm`, « Bloquer <instance> » en `.btn-ghost.btn-sm` seulement pour une autre instance. Répondre, c'est écrire.
- **Carte de profil** : sous « Envoyer un message », Bloquer / Débloquer et Bloquer <instance> en `.btn-ghost.btn-sm`. Personne n'est prévenu.
- **Paramètres → Confidentialité** : une phrase sur les règles de l'instance, puis « Bloqués » (personnes et `@instances`), Débloquer en `.btn-ghost.btn-sm`. **Compte → Changer d'instance** : instance + pseudo dans une ligne de `.field`, « Déménager », l'avertissement de garder l'ancienne instance quelques jours.

### Réseau (`app-network`)
Globe dans le rail, sous Messages privés, qui ouvre la carte dans la feuille ; l'en-tête dit « Réseau ». La carte est le moment fort de la vue, le reste est sobre.
- **Fond peint une fois** : mer, graticule, terres et nuit forment une image SVG fixe (couleurs lues dans les tokens) ; seules les lucioles, routes et étiquettes sont dans le SVG vivant par-dessus. Sinon chaque image d'animation repeint les côtes et refait le flou de la nuit.
- **Le monde en projection Equal Earth** (aires justes, bords arrondis : sa silhouette fait le cadre, pas de carte encadrée). Mer `--surface-panel`, terre en aplat `--surface-hover` cernée de `--border-strong`, graticule tous les 30° en `--border-subtle`, contour `--border-strong`. Pas de points, pas de halo flou : la précision fait le soin.
- **La nuit, maintenant** : une ombre `--surface-frame` à 78 % sur la moitié du globe où il fait nuit, son bord flouté en crépuscule (position du soleil calculée au chargement, puis toutes les 5 min). La légende la nomme (icône Lucide `Moon`).
- **Chaque instance est une luciole nette** : point plein cerclé de la couleur du cadre ; vert si elle répond, avec un seul anneau quand sa réponse arrive (au chargement et à chaque Revérifier, d'autant plus tard qu'elle est lente), puis plus rien : rien ne clignote en boucle, corail si non, creux cerclé de `--content-secondary` si bloquée. **La mienne est une tête de chat** (la silhouette de l'avatar à oreilles : les oreilles, c'est moi), blanche cerclée de vert, dessinée en dernier. Une cible invisible autour de chaque luciole, pour le doigt. Plusieurs dans un pays : en cercle, d'autant plus large qu'elles sont nombreuses.
- **Routes** : de la mienne, un trait fin continu (pointillé corail si injoignable, à peine visible si bloquée). Sur chaque route vers une instance qui répond, une comète (traîne puis tête claire) fait l'aller à une vitesse qui suit la racine de la latence, puis se repose aussi longtemps. Mouvement réduit : ni comète ni anneau.
- **Étiquettes** : celle de la luciole pointée, sinon la mienne ; au-dessus de toutes les lucioles. `Miaou · miaou.fr`, le domaine en `--content-secondary` (petit texte : jamais de tertiaire) ; à gauche de la luciole près du bord droit ; jamais le nom seul, n'importe quel admin peut s'appeler « ChatON officiel ». Cliquer une luciole amène sa ligne en vue.
- **Sous la carte** : « **6** sur 8 répondent » (le chiffre en `--text-2xl`, accordé : « 1 sur 1 répond »), annoncé aux lecteurs d'écran ; la légende, réduite aux états présents, plus la nuit ; « Vérifié à 21:14 » et Revérifier. Seule mon instance : pas de légende, mais « Pas un chat à l'horizon… » et comment la carte grandit.
- **La liste** : la mienne, puis ce qui demande attention (injoignables, bloquées), puis le reste. Chaque ligne prend le focus au clavier, et le focus allume sa luciole comme le survol (au toucher, pas de survol). Une injoignable dit qui elle touche : « Léa, Sam : vos messages attendront ». Pastille d'état, le nom que l'admin donne à l'instance (`SERVER_NAME`) suivi de `@domaine` atténué, ou `@domaine` seul (le mien en `--accent-text`), contacts et communautés, pays en toutes lettres (pas de drapeaux : Windows n'en a pas), latence en chiffres tabulaires ou un badge Injoignable / Bloquée. Survoler une ligne allume sa luciole, et inversement.

### Avatar (`app-avatar`)
Image de l'instance (via core) ou initiale sur un dégradé de la teinte d'identité de `seed` (clé publique, id de communauté ; `identityHue`, FNV-1a) : la même clé garde toujours la même couleur, deux clés voisines non, jamais un vert (75 à 165° sautés). Filet de lumière en haut. `size` xs / sm / md / lg / xl / 2xl (xs : une communauté à côté de son nom, rayon sm en carré), `shape` circle / square.

### Badges (`.badge`, `.badge-accent`, `.badge.mentions`)
Rôles et comptes. Dans la liste des membres, les rôles sont des sections plutôt que des badges. `.badge.mentions` : le compte des mentions, partout (lignes, rail, Activité), pilule corail ronde de 1,25rem au moins.

### Dialogs (`app-modal`)
Nuit levée, rayon lg, ombre popover, fermeture par la croix, un clic dehors ou Échap. Le contenu se plafonne en `min(Nrem, 100vw - 5rem)` (pas de `%` : le dialogue s'ajuste à son contenu).

### Key text (`.key-text`)
npub, nsec, invitations : mono, puits, coupure n'importe où, sélection en un clic.

## Do's and Don'ts

### Do:
- **Do** prendre chaque valeur dans `_tokens.scss` ; une valeur qui manque devient un token, pas un littéral.
- **Do** réutiliser `.btn`, `.list-row`, `.field`, `.badge`, `app-avatar` avant d'écrire un style de composant.
- **Do** garder un seul `.btn-primary` par vue.
- **Do** montrer le nom partout et le handle entier sur la carte de profil (`dm.label()`, `dm.handle()`).
- **Do** mettre la conversation dans la feuille, la navigation dans le cadre, mon compte en bas sur toute la largeur du rail et de la colonne.
- **Do** laisser `:focus-visible` global faire le focus ; ne pas l'écraser.

### Don't:
- **Don't** `all: unset` sur un bouton : partir de `.btn-ghost` ou `.link`.
- **Don't** de vert au survol, ni en décoration, ni en fond de ligne sélectionnée (règle du vert, règle de la sélection sobre).
- **Don't** de `--content-tertiary` pour du texte lisible.
- **Don't** d'ombre sur ce qui ne flotte pas.
- **Don't** de glyphe Unicode ou d'émoji comme icône : Lucide uniquement (`PawPrint` et `Cat` compris).
- **Don't** de motif de chat sans sens : des oreilles marquent « moi » ; des pattes, seulement l'attente d'une invitation et la 404. Pas de motif de chat dans les états vides.
- **Don't** de deuxième famille de caractères : Inter seule.
- **Don't** de libellé de section en majuscules.
- **Don't** de `100vh` (préférer `100dvh`), ni de largeur en `%` dans un dialogue.
