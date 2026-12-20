//! German texts.

use super::tr::*;

pub static TR: Tr = Tr {
    // base
    nav_main: "Hauptnavigation",
    nav_overview: "Übersicht",
    nav_sources: "Was wird gesichert?",
    nav_restore: "Datei zurückholen",
    nav_retention: "Aufbewahrung",
    nav_history: "Verlauf",
    src_databases: "Datenbanken",
    db_no_docker: "Kein Zugang zu Docker: DOCKER_HOST fehlt",
    db_none: "Keine Datenbank markiert (Label rustic.pg.enable=true)",
    db_form_hint: "Diese Quelle sichert alle Postgres-Datenbanken, deren Container das Label <code>rustic.pg.enable=true</code> tragen. Vor jedem Lauf erstellt easy-rustic mit <code>pg_dump</code> einen frischen Dump; scheitert einer, ist das Backup fehlgeschlagen. Benutzer, Passwort und Datenbank kommen aus den Variablen des Containers (siehe README).",
    db_other_network: |d, n| format!("{d} (nicht erreichbar: easy-rustic fehlt im Netz {n})"),
    nav_settings: "Einstellungen",
    theme_label: "Darstellung",
    theme_system: "System",
    theme_light: "Hell",
    theme_dark: "Dunkel",
    switch_lang: "Switch to English",
    logout: "Abmelden",
    source_code: "Quellcode",
    footer_credit: "mit ❤️ und 🤖 programmiert",
    storage_target: "Speicherziel",
    local_folder: "Lokaler Ordner",
    not_set_up: "nicht eingerichtet",
    st_no_target: "Noch kein Speicherziel",
    st_no_target_text: "Trage zuerst ein, wohin die Backups gehen, z. B. Infomaniak Swiss Backup oder einen anderen S3-Speicher.",
    st_enter_target: "Speicherziel eintragen",
    tg_intro: "Wohin die Backups gehen: ein S3-Speicher, ein WebDAV-Speicher, ein Server per SFTP oder ein REST-Server auf einer zweiten NAS. Schlüssel und Passwörter werden in der Datenbank unter /data gespeichert und nie angezeigt.",
    tg_ready: "verbunden",
    tg_missing: "noch nicht eingerichtet",
    tg_error: "Fehler",
    tg_checking: "wird geprüft",
    tg_endpoint: "S3-Adresse",
    tg_endpoint_ph: "z. B. s3.swiss-backup04.infomaniak.com",
    tg_bucket: "Bucket",
    tg_path: "Ordner im Bucket",
    tg_bucket_hint: "Gibt es den Bucket noch nicht, legt „Speicherziel einrichten“ in der Übersicht ihn an.",
    tg_access_key: "Access Key",
    tg_secret_key: "Secret Key",
    tg_region: "Region",
    tg_region_hint: "Nur nötig, wenn der Anbieter eine verlangt; sonst leer lassen.",
    tg_password: "Repository-Passwort",
    tg_pw_new: "leer lassen: easy-rustic erzeugt ein sicheres Passwort",
    tg_pw_hint: "Ohne dieses Passwort lassen sich die Backups nicht lesen, auch nicht im Notfall mit restic. Für ein bestehendes Repository gib dessen Passwort ein. Eine Änderung hier ändert nicht das Repository, nur das Passwort, mit dem easy-rustic es öffnet.",
    tg_repo_env: "Die Adresse kommt aus <code>RUSTIC_REPOSITORY</code> und hat Vorrang vor den Feldern hier.",
    tg_err_endpoint: "Gib die S3-Adresse ohne Pfad an, z. B. s3.swiss-backup04.infomaniak.com.",
    tg_err_bucket: "Der Bucket-Name braucht 3 bis 63 Zeichen: Kleinbuchstaben, Ziffern, Punkte und Bindestriche, z. B. nas-backup. Er ist frei wählbar; nicht der Benutzer- oder Projektname des Anbieters.",
    tg_err_path: "Der Ordner im Bucket darf kein „..“ enthalten.",
    tg_err_pw: "Das Repository-Passwort braucht mindestens 10 Zeichen.",
    tg_pw_title: "Dein Repository-Passwort",
    tg_pw_text: "easy-rustic hat dieses Passwort erzeugt. Speichere es jetzt in deinem Passwortmanager: Ohne es lassen sich die Backups nicht lesen, auch nicht im Notfall ohne easy-rustic. Es wird nur dieses eine Mal angezeigt.",
    tg_copy: "Kopieren",
    tg_pw_continue: "Gesichert – weiter",
    tg_kind: "Art des Speicherziels",
    tg_kind_s3: "S3-Speicher",
    tg_kind_s3_hint: "z. B. Infomaniak Swiss Backup, Backblaze B2, Wasabi, Hetzner, Cloudflare R2",
    tg_kind_webdav: "WebDAV",
    tg_kind_webdav_hint: "z. B. Nextcloud, kDrive, Hetzner Storage Box, pCloud",
    tg_webdav_url: "WebDAV-Adresse mit Ordner",
    tg_webdav_ph: "z. B. https://cloud.example.com/remote.php/dav/files/name/backup",
    tg_webdav_hint: "Die Adresse samt Ordner, in den die Backups sollen; der Ordner wird angelegt. Ohne „https://“ nimmt easy-rustic https an.",
    tg_webdav_auth_hint: "Nutze ein App-Passwort, wenn der Dienst eines anbietet (Nextcloud, kDrive).",
    tg_err_webdav: "Gib die WebDAV-Adresse ohne Benutzer und Passwort an, z. B. https://cloud.example.com/remote.php/dav/files/name/backup.",
    tg_kind_sftp: "SFTP",
    tg_kind_sftp_hint: "z. B. Hetzner Storage Box, rsync.net, eigener Server",
    tg_sftp_host: "Server",
    tg_sftp_host_ph: "z. B. u12345.your-storagebox.de oder server.example.com:2222",
    tg_sftp_path: "Ordner auf dem Server",
    tg_sftp_path_ph: "z. B. /backups/nas",
    tg_sftp_path_hint: "Wird angelegt, wenn es ihn noch nicht gibt.",
    tg_sftp_key: "Öffentlicher Schlüssel von easy-rustic",
    tg_sftp_key_hint: "easy-rustic meldet sich mit diesem Schlüssel an, nicht mit einem Passwort. Trage ihn auf dem Server in <code>~/.ssh/authorized_keys</code> ein oder dort, wo dein Anbieter SSH-Schlüssel verwaltet. Der private Schlüssel liegt unter /data/ssh.",
    tg_sftp_key_error: |e| format!("Kein SSH-Schlüssel: {e}"),
    tg_sftp_hostkey: "Beim ersten Verbinden merkt sich easy-rustic den Schlüssel des Servers. Ändert er sich später, verbindet sich easy-rustic nicht mehr: Schutz davor, dass sich jemand als dein Server ausgibt.",
    tg_err_sftp: "Gib den Server als Name oder Name:Port an, z. B. box.example.de:23, und den Benutzer ohne @.",
    tg_err_sftp_path: "Der Ordner auf dem Server darf kein „..“ enthalten.",
    tg_sftp_forget: "Server-Schlüssel zurücksetzen",
    tg_kind_rest: "REST-Server",
    tg_kind_rest_hint: "rest-server, z. B. auf einem zweiten NAS",
    tg_rest_url: "Adresse des REST-Servers",
    tg_rest_ph: "z. B. https://nas2.example.com:8000/easy-rustic",
    tg_rest_hint: "Ohne „http://“ nimmt easy-rustic http an. Über das Internet nur mit https.",
    tg_rest_user: "Benutzer",
    tg_rest_password: "Passwort",
    tg_rest_auth_hint: "Nur nötig, wenn der rest-server mit Anmeldung läuft (.htpasswd).",
    tg_err_rest: "Gib die Adresse des REST-Servers ohne Benutzer und Passwort an, z. B. https://nas2:8000/easy-rustic.",
    nav_collapse: "Einklappen",
    nav_expand: "Ausklappen",
    storage_used: "Speicher belegt",
    login_title: "Anmelden",
    login_intro: "Melde dich an, um deine Backups zu sehen.",
    password: "Passwort",
    login_failed: "Das Passwort stimmt nicht. Versuche es noch einmal.",
    err_not_found: "Seite nicht gefunden",
    err_not_found_hint: "Zurück zur Übersicht und von dort weiter.",
    err_internal: "Da ist etwas schiefgegangen",
    err_internal_hint: "Lade die Seite neu. Hilft das nicht, steht die Ursache im Log des Containers.",
    to_overview: "Zur Übersicht",
    save: "Speichern",
    cancel: "Abbrechen",
    back: "Zurück",
    saved: "Gespeichert.",
    tech_details: "Technische Details",
    progress: "Fortschritt",
    failed: "fehlgeschlagen",
    never: "Noch nie",
    login_locked: |m| format!("Zu viele Fehlversuche. Bitte in {m} Minuten erneut versuchen."),
    // fmt
    thousands_sep: ".",
    decimal_sep: ",",
    weekdays: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    months_short: [
        "Jan", "Feb", "März", "Apr", "Mai", "Juni", "Juli", "Aug", "Sep", "Okt", "Nov", "Dez",
    ],
    greetings: ["Guten Morgen", "Guten Tag", "Guten Abend"],
    duration,
    day,
    when: |d, time| format!("{}, {time} Uhr", day(d)),
    when_in_text,
    date,
    ago,
    // overview
    no_data: "Noch keine Daten",
    retry: "Erneut versuchen",
    backup_now: "Jetzt sichern",
    show_all: "Alle anzeigen",
    ov_intro: "Hier siehst du auf einen Blick, ob deine Daten sicher sind.",
    ov_metrics: "Kennzahlen",
    ov_recent: "Letzte Backups",
    ov_no_runs: "Noch keine Backups gelaufen.",
    ov_reported_problem: "Gemeldetes Problem:",
    ov_no_problem: "Kein Problem gemeldet. Home Assistant meldet sich, wenn ein Backup ausbleibt oder fehlschlägt.",
    ov_to_ha: "Zur Home-Assistant-Seite",
    st_init_running: "Speicherziel wird eingerichtet",
    st_cleanup_running: "Alte Stände werden aufgeräumt",
    st_rollover_running: "Speichergrenze wird geprüft",
    st_refresh_running: "Kennzahlen werden aktualisiert",
    st_preparing: "Wird vorbereitet …",
    st_setup: "Speicherziel einrichten",
    st_unreachable: "Speicherziel nicht erreichbar",
    st_no_sources: "Noch nichts zum Sichern",
    st_no_sources_text: "Lege unter „Was wird gesichert?“ fest, welche Ordner gesichert werden.",
    st_no_backup: "Noch kein Backup vorhanden",
    st_no_backup_text: "Starte das erste Backup mit „Jetzt sichern“. Es dauert beim ersten Mal am längsten.",
    st_no_ok_yet: "Es gibt noch kein erfolgreiches Backup.",
    st_all_safe: "Alles gesichert",
    m_protected: "Gesicherte Daten",
    m_no_data: "noch keine Daten",
    m_points: "Wiederherstellungspunkte",
    m_none_yet: "noch keine",
    m_restore_test: "Letzter Restore-Test",
    m_test_passed: "Bestanden",
    m_next_test: |d| format!("nächster am {d}"),
    m_test_off: "automatischer Test ausgeschaltet",
    fc_needs_week: "Prognose ab 7 Tagen Verlauf",
    fc_exhausted: "Kontingent ist ausgeschöpft",
    fc_not_growing: "Speicherbedarf wächst derzeit nicht",
    fc_years: "reicht noch über 5 Jahre",
    fc_weeks: "reicht nur noch wenige Wochen",
    new_data: |a| format!("{a} neue Daten"),
    st_backup_running: |s| format!("Backup läuft – {s}"),
    st_restore_running: |s| format!("{s} wird zurückgeholt"),
    st_measuring: |b, restore| {
        format!(
            "Umfang wird ermittelt … · {b} {}",
            if restore { "zurückgeholt" } else { "geprüft" }
        )
    },
    st_progress: |pct, done, total, speed, restore| {
        format!(
            "{pct} % · {done} von {total} {} · {speed}/s",
            if restore { "zurückgeholt" } else { "geprüft" }
        )
    },
    st_eta: |d| format!("noch ca. {d}"),
    st_queued: |n| format!(" · danach noch {n} weitere"),
    st_setup_text: |t| {
        format!(
            "Am Speicherziel ({t}) gibt es noch kein Backup-Repository. Lege es einmalig an; danach kannst du sichern."
        )
    },
    st_last_ok: |a| format!("Letztes erfolgreiches Backup: {a}."),
    st_failed: |s| format!("Backup von „{s}“ fehlgeschlagen"),
    st_last_backup: |w| format!("Letztes Backup {w}"),
    st_sources: |n| format!("{n} Quellen"),
    m_in_sources: |n| {
        if n == 1 {
            "in 1 Quelle".into()
        } else {
            format!("in {n} Quellen")
        }
    },
    m_no_quota: |v| format!("Kein Kontingent eingestellt ({v})"),
    m_oldest: |d| format!("ältester vom {d}"),
    fc_months: |m| {
        if m == 1 {
            "reicht noch ca. 1 Monat".into()
        } else {
            format!("reicht noch ca. {m} Monate")
        }
    },
    engine_error,
    // sources
    edit: "bearbeiten",
    name: "Name",
    folder: "Ordner",
    folder_path: "Ordnerpfad",
    patterns_hint: "<code>*</code> steht für beliebige Zeichen, <code>**</code> für beliebig viele Ordner.",
    src_paused: "Pausiert",
    src_never: "Noch nie gesichert",
    src_failed: "Fehlgeschlagen",
    src_ok: "Gesichert",
    src_add: "Quelle hinzufügen",
    src_gap: "Nicht gesichert:",
    src_gap_text: "Dieser Ordner gehört zu keiner Quelle. Fällt die NAS aus, ist er weg.",
    src_gap_add: "Als Quelle einrichten",
    src_none: "Noch keine Quelle",
    src_none_text: "Lege fest, welche Ordner gesichert werden. Du wählst sie aus den Ordnern, die in compose.yml eingebunden sind.",
    src_first: "Erste Quelle anlegen",
    src_size: "Größe",
    src_last: "Zuletzt",
    src_excludes: "Ausnahmen",
    src_type_folder: "Ordner",
    src_type_snapshot: "NAS-Snapshot",
    src_type_database: "Datenbanken",
    src_back: "Zurück zu allen Quellen",
    src_pick_hint: "Wähle den Ordner unten aus. Zur Auswahl stehen die Ordner unter",
    src_loading: "Ordner werden geladen …",
    src_nas_snapshots: "NAS-Snapshots",
    src_snapshot_mode: "Der Ordner enthält die täglichen Snapshots der NAS – immer den neuesten sichern",
    src_snapshot_hint: "So wird ein ruhender Stand gesichert. Gesichert wird er unter dem festen Pfad des Ordners, damit jedes Backup auf dem vorigen aufbaut. Der neueste Snapshot ist der mit dem höchsten Namen, z. B. dem spätesten Datum. Kommt 36 Stunden lang kein neuer dazu, schlägt das Backup fehl.",
    src_newest: "Neuester Snapshot:",
    src_subpath: "Unterordner im Snapshot (optional)",
    src_subpath_placeholder: "z. B. Fotos",
    src_description: "Beschreibung (optional)",
    src_excludes_label: "Ausnahmen (optional, ein Muster pro Zeile)",
    src_excludes_hint: "Passende Dateien und Ordner werden nicht gesichert.",
    src_global_before: "Zusätzlich gilt, was in den",
    src_global_after: "für alle Quellen ausgenommen ist",
    src_enabled: "Aktiv – beim Zeitplan und bei „Jetzt sichern“ mitsichern",
    src_remove: "Quelle entfernen",
    src_remove_text: "Der Ordner wird künftig nicht mehr gesichert. Die bisherigen Backups bleiben erhalten und lassen sich weiter zurückholen, bis die Aufbewahrung sie aufräumt.",
    src_remove_yes: "Ja, Quelle entfernen",
    src_take_folder: "Diesen Ordner übernehmen",
    src_no_subdirs: "Keine Unterordner.",
    src_err_name: "Gib der Quelle einen Namen, z. B. „Fotos“.",
    src_err_subpath: "Der Unterordner darf nicht mit „..“ nach oben führen.",
    src_newest_in: |p| format!("neuester NAS-Snapshot in {p}"),
    src_patterns: |n| match n {
        0 => "keine".into(),
        1 => "1 Muster".into(),
        n => format!("{n} Muster"),
    },
    src_summary: |n, total, when| {
        format!(
            "{} · zusammen {total} · {when}",
            if n == 1 {
                "1 Quelle".to_string()
            } else {
                format!("{n} Quellen")
            }
        )
    },
    src_err_path: |r| {
        format!(
            "Der Ordner wurde nicht gefunden oder liegt außerhalb von {r}. Wähle ihn im Ordner-Browser aus."
        )
    },
    src_err_root: |r| {
        format!("{r} ist nicht eingebunden. Binde deine Volumes in compose.yml darunter ein.")
    },
    src_err_read: |e| format!("Der Ordner lässt sich nicht lesen: {e}"),
    src_remove_q: |n| format!("„{n}“ entfernen?"),
    sched_daily: |night, time| {
        format!(
            "{} um {time} Uhr",
            if night { "jede Nacht" } else { "täglich" }
        )
    },
    sched_cron: |e| format!("nach Zeitplan „{e}“"),
    // restore
    pt_week: "Wochenstand",
    pt_month: "Monatsstand",
    pt_year: "Jahresstand",
    rs_all_sources: "Alle Quellen",
    rs_no_folder: "Diesen Ordner gibt es in diesem Stand nicht.",
    rs_source: "Quelle",
    rs_intro: "Wähle einen Zeitpunkt, such die Datei und hol sie dir zurück. Deine aktuellen Daten bleiben unangetastet.",
    rs_started_where: "Den Fortschritt siehst du in der <a href=\"/\">Übersicht</a>, das Ergebnis im <a href=\"/history\">Verlauf</a>.",
    rs_step_point: "Zeitpunkt wählen",
    rs_points: "Zeitpunkte",
    rs_step_find: "Datei finden",
    rs_state: "Stand",
    rs_search_placeholder: "Dateiname suchen, z. B. rechnung",
    rs_search: "Dateien durchsuchen",
    rs_restore: "Zurückholen",
    rs_nothing: "Nichts ausgewählt",
    rs_and: "und",
    rs_where: "Wohin?",
    rs_to_dir: "In den Restore-Ordner",
    rs_date: "Datum",
    rs_recommended: "empfohlen",
    rs_to_original: "An den Originalort",
    rs_later: "kommt später",
    rs_zip: "Ganzen Ordner herunterladen (.zip)",
    rs_empty: "Noch nichts zum Zurückholen",
    rs_empty_text: "Sobald das erste Backup gelaufen ist, findest du hier jeden gesicherten Stand.",
    rs_loading: "Die Dateiliste dieses Stands wird geladen … Beim ersten Öffnen kann das bei vielen Dateien eine Minute dauern.",
    rs_folder_empty: "Dieser Ordner ist leer.",
    rs_select: "auswählen",
    rs_download: "Herunterladen",
    rs_truncated: "Es gibt mehr Treffer; grenze die Suche weiter ein.",
    rs_started: |n| {
        if n == 1 {
            "Der Eintrag wird zurückgeholt.".into()
        } else {
            format!("{n} Einträge werden zurückgeholt.")
        }
    },
    rs_entries: |n| {
        if n == 1 {
            "1 Eintrag".into()
        } else {
            format!("{n} Einträge")
        }
    },
    rs_folders: |n| {
        if n == 1 {
            "1 Ordner".into()
        } else {
            format!("{n} Ordner")
        }
    },
    rs_restore_n: |n| {
        if n == 1 {
            "1 Eintrag zurückholen".into()
        } else {
            format!("{n} Einträge zurückholen")
        }
    },
    rs_not_found: |q| format!("Nichts gefunden für „{q}“."),
    // retention
    save_changes: "Änderungen speichern",
    ret_title: "Wie lange wird aufbewahrt?",
    ret_intro: "Ältere Stände werden automatisch ausgedünnt, damit der Speicher nicht vollläuft.",
    ret_saved: "Gespeichert. Die neuen Regeln gelten ab dem nächsten Aufräumen.",
    ret_presets: "Vorlagen",
    ret_in_words: "In Worten",
    ret_less: "Weniger",
    ret_more: "Mehr",
    ret_expert: "Für Profis – entspricht in restic",
    ret_preview: "Vorschau",
    ret_storage_today: "Speicher heute",
    ret_used: "belegt",
    ret_cleanup: "Automatisch aufräumen",
    ret_cleanup_now: "Jetzt aufräumen",
    cl_waiting_first: "Wartet auf den ersten Lauf",
    cl_regular: "Läuft regelmäßig",
    cl_busy: "Läuft gerade oder wartet.",
    lim_text: "Wird der Speicher zu voll, löscht easy-rustic die ältesten Stände, bis wieder Platz ist. Die jüngsten Stände bleiben immer erhalten.",
    lim_from: "Eingreifen ab",
    lim_from_value: "85 % belegt",
    lim_keep: "Immer behalten",
    lim_keep_value: "letzte 14 Tage",
    lim_ha: "Home Assistant wird informiert, sobald es greift",
    lim_needs_quota: "Braucht ein Kontingent: EASY_RUSTIC_STORAGE_QUOTA_GB ist nicht gesetzt.",
    lim_held: "Ausgesetzt: Das letzte Backup war auffällig groß. Es wurde nichts gelöscht.",
    lim_too_small: "Das Kontingent reicht nicht, obwohl alte Stände gelöscht wurden.",
    lim_never: "Bisher nie ausgelöst",
    presets: ["Sparsam", "Ausgewogen", "Gründlich"],
    preset_desc: [
        "Eine Woche täglich, danach ein Stand pro Monat für ein halbes Jahr.",
        "Zwei Wochen täglich, zwei Monate wöchentlich, ein Jahr monatlich.",
        "Ein Monat täglich, ein halbes Jahr wöchentlich, dazu Jahresstände.",
    ],
    ret_rules: [
        "Jeden Tag einen Stand behalten für",
        "Danach jede Woche einen Stand für",
        "Danach jeden Monat einen Stand für",
        "Danach jedes Jahr einen Stand für",
    ],
    weekdays_full: [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ],
    sched_weekly: |d, time| format!("Jeden {} um {time} Uhr", TR.weekdays_full[d]),
    ret_estimate: |n, until, rec| {
        format!(
            "{n} Stände, reicht {until} zurück{}",
            if rec { " · empfohlen" } else { "" }
        )
    },
    ret_amount,
    ret_of: |q| format!("von {q}"),
    ret_points: |d| format!("Wiederherstellungspunkte bei täglichem Backup, reicht {d} zurück"),
    ret_remove_now: |n| {
        if n == 1 {
            "Beim nächsten Aufräumen fällt 1 vorhandener Stand weg.".into()
        } else {
            format!("Beim nächsten Aufräumen fallen {n} vorhandene Stände weg.")
        }
    },
    cl_never: |next| match next {
        Some(n) => format!("Noch nie gelaufen. Zum ersten Mal: {n}."),
        None => "Noch nie gelaufen.".into(),
    },
    cl_last_failed: |ago, e| format!("Zuletzt {ago} fehlgeschlagen: {e}"),
    cl_last_ok: |ago, r| format!("Zuletzt {ago} – {r}."),
    cl_overdue: |d| format!("Seit über {d} Tagen nicht aufgeräumt"),
    lim_too_many: |m| {
        format!(
            "Abgebrochen: Es müssten mehr als {m} alte Stände gelöscht werden. Es wurde nichts gelöscht."
        )
    },
    lim_last: |ago, n, freed| {
        format!(
            "Zuletzt {ago}: {} gelöscht, {freed} frei",
            if n == 1 {
                "1 Stand".to_string()
            } else {
                format!("{n} Stände")
            }
        )
    },
    // ha
    copied: "Kopiert ✓",
    ha_error: "Fehler",
    ha_on: "an",
    ha_off: "aus",
    ha_none_yet: "noch keins",
    ha_never: "noch nie",
    ha_button: "Taste",
    ha_no_publish: "noch keine Meldung gesendet",
    ha_backup_running: "Backup läuft",
    ha_connected_mqtt: "Verbunden über MQTT",
    ha_intro: "meldet seinen Zustand live an Home Assistant. Dort entscheidest du, wie du benachrichtigt wirst.",
    ha_test: "Testmeldung senden",
    ha_test_running: "Testmeldung läuft (60 s)",
    ha_not_connected: "Noch nicht verbunden",
    ha_not_connected_text: "Trage in den Einstellungen deinen MQTT-Broker ein, z. B. das Mosquitto-Add-on von Home Assistant.",
    ha_change: "Verbindung ändern",
    ha_set_up: "Jetzt einrichten",
    ha_entities: "Entitäten",
    ha_disable: "deaktivieren",
    ha_enable: "aktivieren",
    ha_when: "Wann gilt es als Problem?",
    ha_switches: "Schaltet",
    ha_switches_after: "ein – darauf reagiert deine Automation.",
    ha_active_now: "Gerade aktiv:",
    ha_threshold: "Schwelle",
    ha_save_rules: "Regeln speichern",
    ha_preview: "So sieht es in HA aus",
    ha_copy: "Beispiel-Automation kopieren (YAML)",
    ha_show_automation: "Automation ansehen",
    rule_no_backup: "Kein erfolgreiches Backup seit",
    rule_hours: "Stunden",
    rule_backup_failed: "Ein Backup ist fehlgeschlagen",
    rule_storage: "Speicher zu mehr als",
    rule_storage_unit: "% belegt",
    rule_restore_test: "Restore-Test fehlgeschlagen",
    rule_later: "ab Meilenstein 4",
    rule_prune: "Aufräumen nicht gelaufen seit",
    rule_days: "Tagen",
    rule_rollover: "Speichergrenze hat alte Stände gelöscht",
    rule_rollover_blocked: "Speichergrenze wegen auffällig großem Backup ausgesetzt",
    rule_quota: "Kontingent reicht trotz Speichergrenze nicht",
    pr_test: "Testmeldung aus easy-rustic",
    pr_backup_failed: "Das letzte Backup ist fehlgeschlagen",
    pr_rollover_blocked: "Auffällig großes Backup: Die Speichergrenze löscht nichts",
    pr_quota_too_small: "Das Kontingent reicht trotz Speichergrenze nicht",
    ent_status: "Status",
    ent_problem: "Problem",
    ent_last_backup: "Letztes erfolgreiches Backup",
    ent_backup_button: "Backup jetzt starten",
    ent_suspicious: "Auffällig großes Backup",
    ent_quota: "Kontingent zu klein",
    mq_not_set_up: "Noch nicht eingerichtet",
    mq_connecting: "Verbindung wird aufgebaut …",
    mq_connected: "Verbunden",
    ha_automation: [
        "Backup-Problem melden",
        "durch deinen Benachrichtigungsdienst ersetzen",
        "Backup braucht Aufmerksamkeit",
    ],
    ha_last_publish: |a| format!("letzte Meldung {a}"),
    ha_device: |a| format!("Gerät „{a}“ per Discovery"),
    ha_active: |a, n| format!("{a} von {n} aktiv"),
    ent_model: |v| format!("Backup mit {v}"),
    pr_no_backup: |h| format!("Kein erfolgreiches Backup seit {h} Stunden"),
    pr_storage: |p| format!("Speicher zu {p} % belegt"),
    pr_restore_test: "Der letzte Restore-Test ist fehlgeschlagen",
    pr_prune_overdue: |d| format!("Seit {d} Tagen nicht aufgeräumt"),
    pr_rollover: |n| {
        if n == 1 {
            "Die Speichergrenze hat 1 alten Stand gelöscht".into()
        } else {
            format!("Die Speichergrenze hat {n} alte Stände gelöscht")
        }
    },
    pr_rollover_too_many: |m| {
        format!("Die Speichergrenze müsste mehr als {m} alte Stände löschen und hat abgebrochen")
    },
    mq_failed,
    // settings
    set_schedule_invalid: "Der Zeitplan ist ungültig; es laufen keine automatischen Backups.",
    set_err_port: "Der Port muss eine Zahl zwischen 1 und 65535 sein, meist 1883.",
    set_err_bandwidth: "Gib die Bandbreite als ganze Zahl in MBit/s an, z. B. 20, oder lass das Feld leer für unbegrenzt.",
    set_err_host: "Gib beim Broker nur den Namen oder die IP-Adresse an, z. B. 192.168.1.10.",
    set_err_cron: "Der Cron-Ausdruck ist ungültig. Beispiel: „0 2 * * *“ für jede Nacht um 02:00 Uhr.",
    set_intro: "Verbindung zu Home Assistant, Zeitplan, Hinweise auf nicht gesicherte Ordner und die Konfiguration als Datei.",
    set_imported: "Die Konfiguration wurde übernommen.",
    set_mqtt_intro: "easy-rustic meldet sich über den MQTT-Broker bei Home Assistant an, z. B. beim Mosquitto-Add-on. Lege dort am besten einen eigenen Benutzer für easy-rustic an.",
    set_broker: "Broker (Name oder IP-Adresse)",
    set_broker_placeholder: "z. B. 192.168.1.10",
    set_user: "Benutzer",
    set_pw_set: "gesetzt ✓",
    set_pw_keep: "gesetzt ✓ – leer lassen, um es zu behalten",
    set_pw_clear: "Gespeichertes Passwort löschen",
    set_ha_lang: "Sprache in Home Assistant",
    set_ha_lang_hint: "Für die Namen der Entitäten und die Problemtexte.",
    set_advanced: "Für Fortgeschrittene",
    set_prefix: "Discovery-Präfix",
    set_pw_hint: "Das Passwort wird in der Datenbank unter /data gespeichert und nie angezeigt. Wer es dort nicht haben will, setzt stattdessen <code>EASY_RUSTIC_MQTT_PASSWORD_FILE</code> als Docker-Secret.",
    set_save_connect: "Speichern und verbinden",
    set_schedule: "Zeitplan",
    set_daily_at: "Täglich um",
    set_time: "Uhrzeit",
    set_oclock: "Uhr",
    set_cron: "Eigener Cron-Ausdruck",
    set_schedule_hint: "Die NAS legt ihre Snapshots um 01:00 Uhr an; ein Backup danach sichert den frischen Stand.",
    set_bandwidth: "Bandbreite zum Speicherziel",
    set_bandwidth_short: "Bandbreite",
    set_bandwidth_intro: "Begrenzt, wie schnell easy-rustic mit dem Speicherziel Daten austauscht, damit das erste große Backup nicht die ganze Leitung belegt. Gilt in beide Richtungen, also auch beim Zurückholen. Ein laufendes Backup behält seinen Wert, die Änderung greift beim nächsten.",
    set_at_most: "Höchstens (MBit/s)",
    set_unlimited: "unbegrenzt",
    set_bandwidth_hint: "Leer lassen für unbegrenzt. Als Faustregel etwa die Hälfte deiner Upload-Geschwindigkeit. Wirkt nur bei S3-Speicherzielen.",
    set_gaps: "Nicht gesicherte Ordner anzeigen",
    set_gaps_intro: "Diese Ordner erscheinen unter „Was wird gesichert?“ als Warnung, solange keine Quelle sie enthält, z. B. das Verzeichnis mit den VM-Images.",
    set_one_path: "Ein Pfad pro Zeile",
    set_excludes: "Bei allen Quellen ausnehmen",
    set_excludes_intro: "Diese Muster gelten für jede Quelle, zusätzlich zu ihren eigenen Ausnahmen. Gedacht für Systemdateien, Papierkörbe und Vorschaubilder der NAS.",
    set_one_pattern: "Ein Muster pro Zeile",
    set_excludes_hint: "Ein Muster ohne <code>/</code> passt in jedem Ordner, z. B. <code>.DS_Store</code>.",
    set_config: "Konfiguration als Datei",
    set_config_intro: "Quellen, Zeitpläne, Aufbewahrung, Home-Assistant-Regeln und die Ordner-Hinweise in einer TOML-Datei. Passwörter und der MQTT-Zugang sind nicht enthalten. Die Backups selbst bleiben davon unberührt.",
    set_export: "Exportieren (.toml)",
    set_import: "Datei importieren",
    set_import_hint: "Du siehst erst eine Vorschau. Erst danach wird alles ersetzt.",
    set_preview: "Vorschau anzeigen",
    imp_title: "Konfiguration importieren",
    imp_intro: "Prüfe, was übernommen wird. „Alles ersetzen“ überschreibt Quellen und Einstellungen; die Backups selbst bleiben unberührt.",
    imp_sources: "Quellen",
    imp_removed: "wird entfernt",
    imp_no_sources: "Keine Quellen.",
    imp_apply: "Alles ersetzen",
    imp_unreadable: "Die Datei ließ sich nicht lesen. Wähle eine exportierte .toml-Datei.",
    imp_replaced: "wird ersetzt",
    imp_new: "neu",
    imp_none: "keine",
    imp_gaps: "Ordner-Hinweise",
    imp_ha: "Problem-Regeln, ausgeblendete Entitäten und Sprache",
    imp_daily: "Die Aufbewahrung muss mindestens einen täglichen Stand behalten.",
    imp_no_name: "Eine Quelle hat keinen Namen.",
    set_next: |w| format!("Nächstes Backup: {w}"),
    imp_invalid: |e| format!("Die Datei ist keine gültige easy-rustic-Konfiguration: {e}"),
    imp_version: |v, ok| {
        format!("Die Datei hat Version {v}, diese easy-rustic-Version versteht nur Version {ok}.")
    },
    imp_cron: |plan, e| {
        let name = [
            "Backup-Zeitplan",
            "Aufräum-Zeitplan",
            "Zeitplan des Restore-Tests",
        ][plan];
        format!("Der {name} „{e}“ ist kein gültiger Cron-Ausdruck.")
    },
    imp_twice: |n| format!("Die Quelle „{n}“ kommt doppelt vor."),
    imp_outside: |n, p, r| format!("Der Ordner von „{n}“ ({p}) liegt außerhalb von {r}."),
    imp_subpath: |n| format!("Der Unterordner von „{n}“ führt mit „..“ nach oben."),
    imp_missing: |n, p| {
        format!(
            "Den Ordner von „{n}“ gibt es hier nicht: {p}. Die Quelle wird übernommen, ihre Backups schlagen aber fehl, bis der Ordner da ist."
        )
    },
    // jobs
    h_title: "Verlauf",
    h_intro: "Alle Backups und Aufgaben, die neuesten zuerst.",
    h_empty: "Noch nichts gelaufen.",
    h_backup: "Backup",
    h_restore: "Zurückholen",
    h_cleanup: "Aufräumen",
    h_restore_test: "Restore-Test",
    rt_title: "Restore-Test",
    rt_intro: "Prüft, ob sich deine Backups wirklich zurückholen lassen: liest 1 % der gespeicherten Daten, holt 50 zufällige Dateien (bis 64 MB) in einen Testordner, vergleicht sie mit dem Speicherziel und prüft die Datenbank-Dumps mit pg_restore. Der Testordner wird danach gelöscht.",
    rt_hint: "Standard: am 1. jedes Monats um 05:00 Uhr („0 5 1 * *“). Leer lassen schaltet den automatischen Test aus.",
    rt_now: "Jetzt testen",
    h_rollover: "Speichergrenze",
    h_refresh: "Kennzahlen aktualisieren",
    h_ok: "erfolgreich",
    h_running: "läuft",
    h_waiting: "wartet",
    // statistics
    nav_stats: "Statistik",
    stat_intro: |t| match t {
        Some(t) => {
            format!(
                "Wie deine Backups bei {t} wachsen und welche Quellen am meisten Platz brauchen."
            )
        }
        None => "Wie deine Backups wachsen und welche Quellen am meisten Platz brauchen.".into(),
    },
    stat_range: "Zeitraum",
    stat_range_30: "30 Tage",
    stat_range_90: "90 Tage",
    stat_range_365: "1 Jahr",
    stat_range_all: "Gesamt",
    stat_stored: "Belegt",
    stat_change: |d| format!("{d} im Zeitraum"),
    stat_unchanged: "im Zeitraum unverändert",
    stat_dedup: "Gespart durch Deduplizierung",
    stat_dedup_sub: |b, n| {
        if n == 1 {
            format!("1 Wiederherstellungspunkt bräuchte {b}")
        } else {
            format!("{n} Wiederherstellungspunkte bräuchten {b}")
        }
    },
    stat_backups: "Backups",
    stat_success: |p, f| match f {
        0 => "alle erfolgreich".into(),
        1 => format!("{p} % erfolgreich, 1 fehlgeschlagen"),
        _ => format!("{p} % erfolgreich, {f} fehlgeschlagen"),
    },
    stat_new: "Neue Daten",
    stat_per_day: |b| format!("Ø {b} pro Tag"),
    stat_storage_title: "Speicher im Zeitverlauf",
    stat_storage_hint: "Belegt ist, was das Speicherziel mit allen Wiederherstellungspunkten enthält; gesicherte Daten ist die aktuelle Größe deiner Quellen.",
    stat_series_stored: "Belegt",
    stat_quota: "Kontingent",
    stat_new_title: |b| {
        match b {
            0 => "Neue Daten pro Tag",
            1 => "Neue Daten pro Woche",
            _ => "Neue Daten pro Monat",
        }
        .into()
    },
    stat_new_hint: "Was die Backups nach der Deduplizierung hinzugefügt haben. Ein Ausschlag heißt: Viele Dateien haben sich auf einmal geändert.",
    stat_speed_title: |b| {
        match b {
            0 => "Geschwindigkeit pro Tag",
            1 => "Geschwindigkeit pro Woche",
            _ => "Geschwindigkeit pro Monat",
        }
        .into()
    },
    stat_speed_hint: "Wie viele Daten die Backups pro Sekunde geprüft haben: Größe der Quellen geteilt durch die Dauer. Unveränderte Dateien gehen schnell, neue müssen gelesen und hochgeladen werden. Fällt der Wert dauerhaft ab, lohnt ein Blick auf Netzwerk oder Speicherziel.",
    stat_per_sec: |b| format!("{b}/s"),
    stat_col_speed: "Ø Tempo",
    stat_checked: "Geprüft",
    stat_week_of: |d| format!("Woche ab {d}"),
    stat_n_backups: |n| {
        if n == 1 {
            "1 Backup".into()
        } else {
            format!("{n} Backups")
        }
    },
    stat_short_date: |d, m| format!("{d}. {}", TR.months_short[m]),
    stat_too_little: "Noch zu wenig Verlauf. Das Diagramm füllt sich nach ein paar Tagen mit Backups.",
    stat_no_backups: "Keine Backups in diesem Zeitraum.",
    stat_as_table: "Als Tabelle anzeigen",
    stat_col_date: "Datum",
    stat_sources_title: "Quellen nach Größe",
    stat_sources_hint: "Größe und Dateien laut letztem erfolgreichem Backup; die übrigen Spalten gelten für den gewählten Zeitraum.",
    stat_col_source: "Quelle",
    stat_col_size: "Größe",
    stat_col_files: "Dateien",
    stat_col_new: "Neue Daten",
    stat_col_avg: "Ø pro Backup",
    stat_col_duration: "Ø Dauer",
    stat_col_dur: "Dauer",
    stat_col_success: "Erfolgreich",
    stat_no_sources: "Noch keine Quelle gesichert.",
    stat_largest_title: "Größte Backups",
    stat_largest_hint: "Die Läufe dieses Zeitraums, die am meisten neue Daten hinzugefügt haben.",
    stat_col_when: "Wann",
    msg,
};

fn duration(h: u64, m: u64) -> String {
    match (h, m) {
        (0, 0) => "unter 1 Min".into(),
        (0, m) => format!("{m} Min"),
        (h, 0) => format!("{h} Std"),
        (h, m) => format!("{h} Std {m} Min"),
    }
}

fn day(d: &Day) -> String {
    match d {
        Day::Today => "Heute".into(),
        Day::Yesterday => "Gestern".into(),
        Day::Date {
            weekday,
            day,
            month0,
            year,
        } => {
            let (wd, m) = (TR.weekdays[*weekday], TR.months_short[*month0]);
            match year {
                Some(y) => format!("{wd}, {day}. {m} {y}"),
                None => format!("{wd}, {day}. {m}"),
            }
        }
    }
}

fn when_in_text(d: &Day, time: &str) -> String {
    match d {
        Day::Today => format!("heute um {time} Uhr"),
        Day::Yesterday => format!("gestern um {time} Uhr"),
        _ => format!("am {}, {time} Uhr", day(d)),
    }
}

fn date(day: u32, month0: usize, year: Option<i32>) -> String {
    let m = TR.months[month0];
    match year {
        Some(y) => format!("{day}. {m} {y}"),
        None => format!("{day}. {m}"),
    }
}

fn ago(s: i64) -> String {
    let n = |d: i64| s / d;
    match s {
        0..60 => "gerade eben".into(),
        60..120 => "vor 1 Minute".into(),
        120..3600 => format!("vor {} Minuten", n(60)),
        3600..7200 => "vor 1 Stunde".into(),
        7200..86_400 => format!("vor {} Stunden", n(3600)),
        86_400..172_800 => "vor 1 Tag".into(),
        _ => format!("vor {} Tagen", n(86_400)),
    }
}

fn engine_error(k: ErrorKind) -> String {
    let (problem, next) = match k {
        ErrorKind::NotConfigured => (
            "Es ist noch kein Speicherziel eingetragen.",
            "Trage es unter Einstellungen → Speicherziel ein.",
        ),
        ErrorKind::RepoMissing => (
            "Das Speicherziel ist noch nicht eingerichtet.",
            "Richte es in der Übersicht mit „Speicherziel einrichten“ ein.",
        ),
        ErrorKind::WrongPassword => (
            "Das Passwort für das Speicherziel passt nicht.",
            "Prüfe das Repository-Passwort unter Einstellungen → Speicherziel.",
        ),
        ErrorKind::Incomplete => (
            "Einige Dateien konnten nicht gelesen werden; der Rest ist gesichert.",
            "Sieh in den Details nach, welche Dateien betroffen sind, und prüfe deren Zugriffsrechte.",
        ),
        ErrorKind::SourceMissing => (
            "Der zu sichernde Ordner wurde nicht gefunden.",
            "Prüfe, ob der Ordner in compose.yml unter volumes eingebunden ist.",
        ),
        ErrorKind::Unreachable => (
            "Das Speicherziel ist nicht erreichbar.",
            "Prüfe die Internetverbindung der NAS und Adresse und Bucket unter Einstellungen → Speicherziel.",
        ),
        ErrorKind::ConnectionLost => (
            "Die Verbindung zum Speicherziel ist während der Übertragung abgebrochen.",
            "Ein Backup versucht easy-rustic nach 10 Minuten einmal erneut, sonst beim nächsten geplanten Lauf.",
        ),
        ErrorKind::AccessDenied => (
            "Das Speicherziel verweigert den Zugriff.",
            "Prüfe Access Key und Secret Key unter Einstellungen → Speicherziel.",
        ),
        ErrorKind::StorageFull => (
            "Das Speicherziel ist voll.",
            "Erhöhe das Kontingent beim Anbieter oder räume alte Stände auf.",
        ),
        ErrorKind::BadConfig => (
            "Die Adresse des Speicherziels ist ungültig.",
            "Prüfe Adresse und Bucket unter Einstellungen → Speicherziel.",
        ),
        ErrorKind::Damaged => (
            "Die Prüfung hat Fehler im Speicherziel gefunden.",
            "Die Details nennen sie. Sichere sofort neu und prüfe das Speicherziel mit restic check.",
        ),
        ErrorKind::SshFailed => (
            "Die SSH-Verbindung zum Server kam nicht zustande.",
            "Prüfe Server, Port und Benutzer und ob der Schlüssel von easy-rustic dort eingetragen ist. Hat sich der Schlüssel des Servers geändert (z. B. nach einer Neuinstallation), setze ihn unter Einstellungen → Speicherziel zurück.",
        ),
        ErrorKind::Other => (
            "rustic hat einen Fehler gemeldet.",
            "Die Details unten nennen die Ursache. Versuche es danach erneut.",
        ),
    };
    format!("{problem} {next}")
}

fn ret_amount(unit: usize, n: u32) -> String {
    const UNITS: [(&str, &str); 4] = [
        ("Tag", "Tage"),
        ("Woche", "Wochen"),
        ("Monat", "Monate"),
        ("Jahr", "Jahre"),
    ];
    let (one, many) = UNITS[unit];
    match n {
        0 => "keine".into(),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn mq_failed(e: &MqttError) -> String {
    let why = match e {
        MqttError::Credentials => "Der Broker lehnt Benutzer oder Passwort ab.".into(),
        MqttError::Refused(code) => format!("Der Broker lehnt die Verbindung ab ({code})."),
        MqttError::Unreachable(e) => format!("Broker nicht erreichbar: {e}."),
        MqttError::Other(e) => format!("Verbindung unterbrochen: {e}."),
    };
    format!("Nicht verbunden: {why}")
}

fn msg(m: &Msg) -> String {
    use crate::web::fmt::bytes;
    match m {
        Msg::Engine { kind } => engine_error(*kind),
        Msg::Unexpected { error } => format!(
            "Unerwarteter Fehler: {error}. Versuche es erneut; hilft das nicht, steht mehr im Log."
        ),
        Msg::Stopped => {
            "Abgebrochen, weil der Container gestoppt wurde. Starte das Backup erneut.".into()
        }
        Msg::Interrupted => "Abgebrochen, weil der Container neu gestartet wurde.".into(),
        Msg::UnknownJob { kind } => format!("Unbekannte Aufgabe „{kind}“."),
        Msg::SourceGone => "Diese Quelle gibt es nicht mehr.".into(),
        Msg::FolderMissing { path } => format!(
            "Der Ordner {path} wurde nicht gefunden. Prüfe, ob er in compose.yml unter volumes eingebunden ist."
        ),
        Msg::NoSnapshot { path } => format!(
            "Im Ordner {path} liegt kein NAS-Snapshot. Prüfe, ob die NAS Snapshots anlegt und der richtige Ordner gewählt ist."
        ),
        Msg::SnapshotStale { hours, newest } => format!(
            "Seit {hours} Stunden ist kein neuer NAS-Snapshot dazugekommen (neuester: {newest}). Prüfe, ob die NAS noch täglich Snapshots anlegt."
        ),
        Msg::RestoreIncomplete => "Der Auftrag zum Zurückholen ist unvollständig.".into(),
        Msg::ListFailed { error } => format!("Die Dateiliste ließ sich nicht laden: {error}"),
        Msg::RestoredTo { dest } => format!("Liegt in {dest}"),
        Msg::Cleaned { removed, freed } => {
            let states = match removed {
                0 => "Keine alten Stände zu entfernen".to_string(),
                1 => "1 alter Stand entfernt".to_string(),
                n => format!("{n} alte Stände entfernt"),
            };
            format!(
                "{states}, {} freigegeben, Integrität geprüft",
                bytes(*freed)
            )
        }
        Msg::EnoughSpace => "Genug Platz, nichts zu tun".into(),
        Msg::RolloverHeld => {
            "Ausgesetzt: Das letzte Backup war auffällig groß, darum wurde nichts gelöscht".into()
        }
        Msg::RolloverTooMany { max } => format!(
            "Abgebrochen: Es müssten mehr als {max} alte Stände gelöscht werden. Nichts gelöscht"
        ),
        Msg::RolloverDone {
            removed,
            freed,
            too_small,
        } => {
            let mut s = match removed {
                0 => "Keine alten Stände, die gelöscht werden dürfen".to_string(),
                1 => format!("1 alter Stand gelöscht, {} frei", bytes(*freed)),
                n => format!("{n} alte Stände gelöscht, {} frei", bytes(*freed)),
            };
            if *too_small {
                s.push_str(". Das Kontingent reicht trotzdem nicht");
            }
            s
        }
        Msg::NoDocker => "Für Datenbanken fehlt der Zugang zu Docker. Trage DOCKER_HOST mit der Adresse des Socket-Proxys in compose.yml ein (siehe README).".into(),
        Msg::DockerFailed { error } => format!(
            "Docker ist über den Socket-Proxy nicht erreichbar: {error}. Prüfe, ob der Proxy läuft und DOCKER_HOST stimmt."
        ),
        Msg::NoDatabases => "Keine Datenbank markiert. Gib dem Postgres-Container das Label rustic.pg.enable=true (siehe README).".into(),
        Msg::DumpFailed { database, error } => format!(
            "Der Dump von {database} ist fehlgeschlagen: {error}. Liegt easy-rustic im selben Docker-Netz wie die Datenbank?"
        ),
        Msg::DumpClientTooOld { database, server, client } => format!(
            "Der Dump von {database} ist fehlgeschlagen: Die Datenbank läuft mit Postgres {server}, easy-rustic hat aber nur pg_dump {client}. Aktualisiere easy-rustic auf ein Image mit neuerem Postgres-Client."
        ),
        Msg::RestoreTestPassed { files, dumps } => {
            let mut s = format!("{files} Dateien zurückgeholt und geprüft");
            if *dumps > 0 {
                s.push_str(&format!(", {dumps} Datenbank-Dumps lesbar"));
            }
            s
        }
        Msg::RestoreTestMismatch { files } => format!(
            "{files} zurückgeholte Dateien stimmen nicht mit dem Speicherziel überein. Starte das Aufräumen mit Prüfung und sieh in die Details."
        ),
        Msg::NothingToTest => "Noch kein Backup, das sich prüfen ließe.".into(),
        Msg::DumpUnreadable { file, error } => format!(
            "Der Dump {file} lässt sich nicht lesen: {error}"
        ),
    }
}
