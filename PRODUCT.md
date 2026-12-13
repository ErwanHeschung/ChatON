# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

D'abord des **communautés** : groupes d'amis, de passionnés, de créateurs, qui parlent tous les jours en salons texte et vocaux et qui ne veulent plus dépendre d'une plateforme (vérification d'âge de Discord en 2026, abonnements, revente de données). Ils attendent le confort de Discord (inscription en un clic, `@pseudo`, notifications, multi-appareil) et un produit qui inspire confiance au premier regard. Ensuite, ceux qui hébergent une instance pour leur communauté (un VPS, un Raspberry Pi) et l'administrent depuis l'app.

## Product Purpose

Une messagerie communautaire (communautés, salons texte et vocaux, messages privés) où le compte appartient à l'utilisateur : son identité est une paire de clés, chaque événement est signé, les MP sont chiffrés de bout en bout, et les instances sont des aides remplaçables et fédérées. Réussir, c'est qu'une communauté quitte Discord sans perdre en confort, et que l'app paraisse aussi finie qu'un produit commercial.

## Positioning

Le seul à réunir la vie communautaire à la Discord, une identité qu'on possède et emporte d'une instance à l'autre (`pseudo@instance`, clé exportable, migration signée), et une finition de produit pro. Stoat copie Discord, Element est pro mais austère et technique, Signal n'a pas de communautés.

## Operating Context

- Desktop (Windows, macOS, Linux) et Android, soignés à égalité : une seule UI web dans Tauri 2, de la fenêtre large au téléphone.
- Usage quotidien et long : on laisse l'app ouverte, on revient lire ce qu'on a manqué, on passe d'une communauté à un MP, on rejoint un vocal.
- Fédération visible : `erwan@a.fr` et `erwan@b.fr` sont deux personnes ; l'UI doit toujours les distinguer.
- Les administrateurs d'instance gèrent règles et blocages depuis la page « Instance ».

## Capabilities and Constraints

- Fonctions : communautés, catégories, salons texte, forum et vocaux, fils, sondages, événements, rôles et permissions, modération, MP et groupes chiffrés (MLS, NIP-17), messages éphémères, accusés de lecture optionnels, appels et partage d'écran (LiveKit), numéros de sécurité, liaison d'appareils, export de clé, carte du réseau, recherche locale, notifications push.
- L'UI n'a aucune logique métier ni crypto : tout passe par les commandes Tauri vers `core`.
- Interface bilingue anglais et français (i18n Angular).
- Termes : communauté (pas « serveur »), salon, MP, instance, handle `pseudo@instance`, clé.

## Brand Commitments

- Le nom **ChatON** reste.
- Le **chat** reste, redessiné en marque sobre.
- **L'idée de la DA actuelle reste** (2026-12-13) : « Nocturne », un chat dans la nuit dont les yeux sont le vert. Le rebrand la rend pro (finition, typographie, disposition), il ne la remplace pas.
- Ne plus ressembler à Discord : on garde son confort, pas sa disposition.

## Evidence on Hand

- Logos actuels : `app/public/ChatON.svg`, `app/public/chatON-logo.svg` (à redessiner).
- Aucune donnée d'usage, aucun témoignage, aucun chiffre d'utilisateurs : ne pas en inventer.

## Product Principles

1. Le confort d'abord : tout ce que Discord fait facilement doit rester facile.
2. La propriété se voit : le handle, l'instance et la vérification de clé sont lisibles partout, sans jargon.
3. La sécurité se montre dans les parcours (vérifier, lier un appareil), pas en badges partout.
4. Une seule app pour l'ordinateur et le téléphone, pensée pour les deux.
5. Calme et fini plutôt que décoratif.

## Accessibility & Inclusion

Contraste WCAG AA, navigation clavier complète sur desktop, `prefers-reduced-motion` respecté, cibles tactiles de 44 px sur mobile.
