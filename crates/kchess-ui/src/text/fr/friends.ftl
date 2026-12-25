# Français (fr). Ébauche traduite par machine, en attente de relecture par des locuteurs natifs.
# French, machine-drafted: a draft awaiting native review.

## Import

friends-filter-by-name = Filtrer par nom
friends-filter-followed-players = Filtrer les joueurs suivis
friends-clear = Effacer
friends-select-all = Tout sélectionner
friends-no-followed-players-found = Aucun joueur suivi trouvé
friends-nobody-new-to-add = Personne de nouveau à ajouter
friends-follow-players-on-lichess-org-and = Suivez des joueurs sur lichess.org et ils apparaîtront ici
friends-everyone-they-follow-is-already-in = Tous leurs abonnements sont déjà dans Abonnements
friends-already-added = { $already } déjà ajoutés
friends-blitz = Blitz { $blitz }
friends-rapid = Rapide { $rapid }
friends-removed-before = Retiré auparavant
friends-via = via { $join }
friends-asking-lichess = Interrogation de Lichess…
friends-players-your-connected-accounts-follow-on = Joueurs suivis par vos comptes connectés sur Lichess
friends-could-not-read-who-it-follows = @{ $account } : abonnements illisibles. { $message }
friends-could-not-reach-lichess = Lichess injoignable : { $error }
friends-selected = { $value } sélectionnés

## Page

friends-lichess-username = Pseudo Lichess
friends-the-players-followed-changed = les joueurs suivis ont changé
friends-the-page-was-shown = la page a été affichée
friends-page-read = page { $entity_id } lue { $reads_started }
friends-asks-for-the-saved-profile-of = { $value } : demande le profil enregistré de { $name }
friends-asks-lichess-for = { $value } : demande { $chunk } à Lichess
friends-ends = { $value } : fin
friends-a-follow-ended = un abonnement a pris fin
friends-stop-following-this-player = Ne plus suivre ce joueur ?
friends-remove = Retirer
friends-deletes-s-stored-games-and-cached =
    { $games ->
        [one] Supprime de cet appareil { $games } partie enregistrée et le profil en cache de @{ $name } ({ $stored }). Vous restez abonné, et une nouvelle synchronisation retélécharge tout.
       *[other] Supprime de cet appareil les { $games } parties enregistrées et le profil en cache de @{ $name } ({ $stored }). Vous restez abonné, et une nouvelle synchronisation retélécharge tout.
    }
friends-clear-this-players-synced-data = Effacer les données de ce joueur ?
friends-clear-data = Effacer
friends-import-followed-players-from-lichess = Importer vos abonnements Lichess
friends-new-games-to-sync = Nouvelles parties à synchroniser
friends-new = Nouveau
friends-status-unknown = Statut inconnu
friends-playing-now = En train de jouer
friends-online = En ligne
friends-seen = {" "}· vu { $f64 }
friends-no-games = Aucune partie
friends-not-synced = Non synchronisé
friends-stop-alerts-when-they-play = Ne plus alerter quand il joue
friends-alert-me-when-they-play = M’alerter quand il joue
friends-challenge = Défier
friends-sync = Synchroniser
friends-import-from-lichess = Importer de Lichess
friends-adds-players-without-downloading-their-games = Ajoute les joueurs sans télécharger leurs parties
friends-sync-all = Tout synchroniser
friends-sync-all-new = Tout synchroniser · { $value } nouveaux
friends-1-player-has-new-games = 1 joueur a de nouvelles parties
friends-players-have-new-games = { $value } joueurs ont de nouvelles parties
friends-player = Joueur
friends-you-vs-them = Vous contre lui
friends-synced = Synchronisé
friends-lichess-username-to-follow = Pseudo Lichess à suivre
friends-follow = Suivre
friends-recent = Récents
friends-follow-your-first-player = Suivez votre premier joueur
friends-see-when-the-players-you-follow = Voyez quand vos abonnements sont en ligne et regardez leurs parties.
friends-timeline = Fil d’actualité
friends-loading = Chargement…
friends-nothing-new = Rien de nouveau
friends-show-more = Afficher plus
friends-follow-player = Suivre un joueur
friends-show-removed = Afficher les { $count } retirés
friends-hide-removed = Masquer les { $count } retirés
friends-remove-description = @{ $name } et ses { $games ->
    [one] { $games } partie enregistrée
   *[other] { $games } parties enregistrées
} ({ $size }) seront supprimés de cet appareil. Ils restent retirés jusqu’à un nouvel ajout.
friends-remove-description-unfollow = @{ $name } et ses { $games ->
    [one] { $games } partie enregistrée
   *[other] { $games } parties enregistrées
} ({ $size }) seront supprimés de cet appareil. Ils restent retirés jusqu’à un nouvel ajout. @{ $account } ne les suivra plus sur Lichess.
friends-players-summary = { $players ->
    [one] { $players } joueur
   *[other] { $players } joueurs
} · { $online } en ligne · { $stored } sur cet ordinateur · { $downloaded } téléchargées
friends-more-actions = Plus d’actions
