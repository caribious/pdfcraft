//! Accented letters: the recognition model knows none and reads each as "?". A word with one in it is
//! almost always a common one, so it is looked up among those.

/// Common Dutch, German, French and Spanish words with letters the model doesn't know, in lower case.
const WORDS: &str = "abhängig abkürzung ablösung abonné abschließend abzüglich acción accès acheté achevé activité activités además \
    adhésion adquisición adressé affrètement agréé algún allmählich amtsträger améliorer anhänger anhängig année \
    années ansprüche anträge août aprobación après apéritif aquí argentinië arrivée arrêt arrêté artículo \
    artículos asociación assemblée assuré assurée assurés así atención auffällig aufklärung aufträge ausführen \
    ausführlich ausführung ausgeführt ausgefüllt ausländer ausländisch ausrüstung ausschließlich australië autobús \
    autorité autorités autorización außen außer außerdem außerhalb avión azië aéreo aéreos aérien año años \
    bedürfnisse befähigung befördert beförderung begründet begründung behält behörde behörden beigefügt beiträge \
    belgië bemühen benötigen benötigt berücksichtigen berücksichtigt berücksichtigung beschließen beschlüsse \
    beschränkt beschränkung beschädigt beschädigung beschäftigt beschäftigung bestätigt bestätigung bevollmächtigt \
    bevollmächtigter bevölkerung bezüglich beëdigd beëdigde beëdiging beëindigd beëindigde beëindigen beëindiging \
    beëindigt beïnvloed beïnvloeden beïnvloedt bientôt bloqué boîte brazilië bußgeld básico bâtiment bâtiments \
    bäckerei bäume bénéfice bénéficiaire bénéficiaires bénévole bücher bürger bürgermeister büro café cafés \
    calculé californië cancelación capacité capitán caractère caractéristiques caraïben caraïbisch caraïbische \
    carrière carrières categorieën categoría certifié chaîne château chèque chèques cliënt cliënten cliëntes \
    cláusula cláusulas clé clés clôture comisión commerciële communiqué compañía compañías complète complètes \
    compétence compétences compétent compétente compétentes comunicación concernée concernées concernés condición \
    confirmación conformité construcción continuüm contraseña contrôle contrôles contrôlé coëfficiënt coöperatie \
    coöperatief coördinaten coördinatie coördinator coördinatoren coördineren coût coûts creëerde creëert creëren \
    crèche crème créance créancier crédito créé créée cumpleaños curaçao curaçaose cuál cuándo cuánto cámara câble \
    cédant cédula célibataire código dafür darüber datenträger decisión declaración demgemäß demnächst depósito \
    dernière después destiné devolución dirección discoördinatie disponibilité divorcé domicilié donnée données \
    drieën drieëntwintig drängen duración durchführen durchführung durchgeführt durée dès débit débiteur débito \
    début décembre décision décisions déclaration déclarations déclaré décès défaut défense définitif définitive \
    délai délais délivrance délivrer délivré délivrée délivrées délivrés déménagement départ département \
    dépassement dépense dépenses déplacement déplacements dépôt dépôts dérogation désignation désigné désistement \
    désormais détail détaillé détails déterminé détérioration développement día días dólar dólares dóór düsseldorf \
    económica económico edición educación effectué effectuée efficiënt efficiënte efficiëntie egoïsme egoïstisch \
    eidgenössisch eigenhändig eigentümer eigentümers einbürgerung einführung eingefügt einschließlich \
    einverständnis einzufügen electrónico eléctrico emisión empfänger empfängerin employée employés endgültig \
    engagé enquête enquêtes enregistré enregistrée enthält entrée entrées entschädigung envío erfüllen erfüllt \
    erfüllung ergänzen ergänzend ergänzt ergänzung erhält erhöht erhöhung erklärt erklärung erklärungen \
    erläuterung erläuterungen ermächtigt ermächtigung ermäßigt ermäßigung erwähnt eröffnet eröffnung español \
    española essentiële está están europäisch europäische europäischen excepción excursión exigé exigée exigées \
    exigés exonéré expedición expéditeur expédition expérience exécution fabriqué facturación familienangehörige \
    feeërieke fenêtre fidélité financière financiële financiën fläche flüssig formalité forêt fotografía \
    französisch français française frontière frère früh früher frühere früherer función fundación fácil fähig \
    fähigkeit fälle fällig fälligkeit fällt félicitations février fêteren física físico fördern förderung förmlich \
    führen führer führerschein führt führung füllen fünf fünfte fünfzehn fünfzig für garantieën garantía gebäude \
    gebäudes gebühr gebühren gebührenfrei gecoördineerd gecreëerd gecreëerde gefährlich gefällt geführt gegenüber \
    gehäuse gehören gehört geklärt geländer gemäß genügend geprüft gepäck gerät geräte gerätenummer geschäft \
    geschäfte geschäftlich geschäftsbedingungen geschäftsführer geschäftsführung geschäftsjahr geschäftsstelle \
    geschützt gespräch gespräche gestión gestützt getränke gewähr gewähren gewährleistung gewährt gewünscht \
    gewünschte geändert geëindigd geëist geëiste geënt geërfd geëvalueerd geïdentificeerd geïdentificeerde \
    geïllustreerd geïmporteerd geïmproviseerd geïnd geïnde geïnformeerd geïnspecteerd geïnstalleerd geïnstalleerde \
    geïntegreerd geïntegreerde geïnteresseerd geïnteresseerde geïnteresseerden geïnvesteerd geïrriteerd geïsoleerd \
    geöffnet geüniformeerd geüpdatet gläubiger glück glücklich grundstück grundstücke größe größen größer größte \
    größten grün gründe gründen gründlich gründung grünen grüße grüßen gänzlich gäste général générale \
    généralement gérant gérante gérer gültig gültigkeit güter habitación halbjährlich hauptsächlich heißt heroïne \
    hinzufügen hiërarchie hiërarchisch hygiëne hábil hände händler häufig häuser hèt hélice héritier hôpital hôtel \
    hôtels höchst höchste höchstens höhe hören ideeën identificación identifié identität identité immatriculé \
    immédiat immédiate immédiatement importación imprimé impôt impôts indiqué indiquée indiquées indiqués \
    individuële indonesië industrieën industriële información inférieur inférieure inglés ingrediënten initiële \
    inländisch inscripción instalación interprète interés intégral intégralement intégralité intéressé intéressés \
    intérieur intérieure intérêt intérêts inversión israël italië jardín journée jurídica jurídico jährig jährlich \
    jährliche jährlichen jüdisch jünger jüngste kapazität kilómetro kilómetros kläger klägerin klären klärung \
    knieën koloniën kopieën kopiëren krankenhäuser kroatië kräftig käse käufer köln können könnte könnten körper \
    körperlich küche kühlschrank kündigen kündigung kündigungsfrist künftig künstler kürzlich libéré limitée \
    limités logé luftfahrzeugführer lumière länder ländern länge längere längstens läuft légal légale légalisé \
    légende législation légère lésé línea líneas löschen löschung lösung lösungen lübeck majorité manière mariée \
    materiële matières matériau matériel maßgebend maßgeblich maßnahme maßnahmen maître maïs mañana mehrjährig \
    meublé mobilité modifié modifiée modèle modèles montée mozaïek máquina más máxima máximo mädchen mängel männer \
    männlich märz mère mètre mètres mécanique médecin médica médical médicale médico mémoire méthode métier même \
    mínima mínimo móvil möbel möchte möchten möglich mögliche möglicherweise möglichkeit möglichkeiten möglichst \
    música mühle münchen mündlich müssen müsste nationalité natürlich navegación naïef ningún niña niñas niño \
    niños nommé notariële notifié numéro numéros nächste nächsten nächster nähe nähere näheres nämlich nécessaire \
    nécessaires nécessité née négociation nötig número números nürnberg nützlich obligación obligé ocupación \
    officiële opción operación opération opérations organisé organización oriëntatie oriënteren paramètre patiënt \
    patiënten país países película pensión persönlich persönliche petición pièce pièces plaît plutôt plätze \
    política poriën posición possibilité potentiële poëzie première premières presentación prestación privé \
    privéles procès procédure procédures propriétaire propriétaires propriété propriétés prostituée protección \
    protégé provisión prämie präsident près préalable préalablement précis précisé précédent précédente \
    prélèvement prélèvements prénom présence présent présente présentes présenté présentée président présumé \
    prévoir prévu prévue prévus prêt prêt-à-porter prórroga próxima próximo prüfen prüft prüfung publiée página \
    páginas père pénalité périmètre période périodes póliza pública público pünktlich qualität qualité quantité \
    quantités quatrième razón recepción rechtmäßig rechtsanwälte rechtsgültig reclamación regelmäßig regelmäßige \
    regelmäßigen región regulär relación remuneración renvoyée représentant représenté reservación resolución \
    responsabilité revisión reçu reçue reëel reële reünie reünies roemenië ruïne ruïnes räume räumlich règlement \
    règlements réalité récent réception réclamation réclamations récupérer récépissé réduction réduit réel réelle \
    réfrigérateur référence références régime réglé réglée régulier régulièrement rémunération réparation \
    réparations répertoire répondre réponse république réseau réservation réservations réservé réservée résidant \
    résidence résident résiliation résilié résoudre résultat résultats réunion révision révoqué rôle \
    rückerstattung rückfahrt rückfrage rückgabe rückgang rückseite rücksendung rücksicht rückstand rücktritt \
    rückzahlung saarbrücken salón schifffahrtstraße schließen schließlich schließt schlägt schlüssel \
    schutzmaßnahmen schweißen schäden schädlich schätzung schön schönen schüler schützen scène sección según \
    selbstständig selbstverständlich selbständig sesión señor señora señores signée situación situé située sleeën \
    slovenië société soirée solidarité solución speciële später spätere spätestens spécial spéciale spécialement \
    spécialisé spécifique stipulé strategieën straße straßen straßenverkehr städte städtisch ständig stärke \
    stärker stück stücke substantiële subvención succès supplémentaire supplémentaires supérieur supérieure \
    suscripción syrië système systèmes sábado sämtliche sämtlichen säule sécurité séjour séparément série sérieux \
    sûreté süden südlich también tatsächlich tatsächliche telefónico teléfono theorieën théâtre todavía totalité \
    transacción transféré troisième tránsito träger très trésorerie tunesië tweeën tweeëndertig tweeëntwintig \
    täglich tätig tätigen tätigkeit tätigkeiten técnica técnico télécopie téléphone télévision tête tête-à-tête \
    título tödlich tür türkei türkisch ubicación unabhängig unfähig ungefähr ungewöhnlich ungültig unités \
    université unmöglich unterstützen unterstützung unverzüglich unverändert ursprünglich ursprüngliche utilisé \
    utilisée vacuüm vacuüms validité variëren variëteit vehículo vehículos verbände verdrängung vereinbarungsgemäß \
    verfügbar verfügbarkeit verfügen verfügt verfügung vergütung verhältnis verhältnisse verificación verkäufe \
    verkäufer verlängern verlängert verlängerung verlässlich vermögen verschlüsselt versión verspätet verspätung \
    verständlich verstöße verstößt versäumt versée verträge verträgen verzögerung verändert veränderung veräußern \
    veräußert veräußerung veröffentlicht veröffentlichung vidéo vigésimo vollständig vollständige vollständigen \
    vollständigkeit volonté vorläufig vorläufige vorräte vorschläge vorzüglich válida válido véhicule véhicules \
    vérification vérifier vérifié vérité vêtement vía vóór völlig wasserstraße wasserstraßen weiterführende weiße \
    widersprüche wählen wählt während währung wäre wären wärme wörter wörtlich wünsche wünschen wünscht würde \
    würden württemberg zeeën zoëven zubehör zufällig zugehörig zukünftig zulässig zulässige zulässigen \
    zulässigkeit zunächst zurück zurückgegeben zurückgesetzt zurückzahlen zurückzuschicken zuständig zuständige \
    zuständigen zuständiger zuständigkeit zusätzlich zusätzliche zusätzlichen zuverlässig zwölf zähler zählt zäune \
    züge züglich zürich ähnlich änderung änderungen écart échange échéance école économique écrit écrite éditeur \
    édition égal égale également électricité électrique électronique élève élément éléments émetteur émis émise \
    émission énergie épocas époque équipage équipement équipements équivalent établi établie établir établissement \
    établissements étage étant état états étranger étrangère étude études été évaluation éventuel éventuelle \
    éventuellement événement één éénmaal éénmalig éénmalige ééns être öffentlich öffentliche öffentlichen öffnen \
    öffnung öffnungszeiten ökologisch öl örtlich örtliche örtlichen österreich österreichisch österreichische \
    última último única únicamente único über überall überblick überein übereinstimmung überfällig übergabe \
    übergeben überhaupt übermittelt übermittlung übernachtung übernahme übernehmen übernimmt überprüfen überprüft \
    überprüfung überschreiten überschrift überschüssig übersetzung übersicht übertragen übertragung überwachung \
    überweisen überweisung überwiesen überzeugt üblich übliche üblichen übrig übrigen übrigens übung";

/// Common Dutch words with an ij, which is read as "?j", "i?" or "?" where its dots run together.
const IJ: &str = "afzonderlijk afzonderlijke altijd bedrijf bedrijven begrijpen belangrijk belangrijke bewijs bij bijdrage bijlage bijlagen \
    bijvoorbeeld bijzonder bijzondere blijf blijft blijven daarbij dagelijks dagelijkse duidelijk duidelijke eindelijk feitelijk fijn gebruikelijk \
    gelijk gelijke gezamenlijk gezamenlijke hierbij hij jaarlijks jaarlijkse kijken koninkrijk krijg krijgen krijgt lijn lijst lijsten maandelijks \
    maandelijkse mijn mogelijk mogelijke namelijk natuurlijk onmiddellijk overlijden partij partijen persoonlijk persoonlijke praktijk prijs prijzen \
    redelijk redelijke rijbewijs rijden rijk schrijven schriftelijk schriftelijke termijn termijnen tijd tijdelijk tijdelijke tijdens tijdig \
    uiterlijk verblijf verdrijven verkrijgen verkrijging verwijderen verwijderd vijf vijfde vijftien vijftig vrij vrijdag vrije vrijwaring \
    waarbij wettelijk wettelijke wij wijk wijze wijzigen wijziging wijzigingen zij zijde zijn";

/// Parts of words that tell a longer one's letter: German and the like join them as they please.
const PARTS: &str = "zurück rück erfüll verzüg überweis verläng häfen küst höhen länd präsent \
    straße prüf änder größ rüst dräng eigentüm gerät behörd ständig gültig mäßig schließ zähl wähl äußer öffn müss könn führ tätig \
    verträg beträg aufträg bestätig gebühr schlüssel österreich propriét matéri délivr indiqué sécurit sociét qualité quantité référen numéro \
    financië officië commercië materië cliënt patiënt coördin coöper creër creëer beëindig beïnvloed geïnt geïnst geïnf geïnc geïmp ideeën";

/// `read` with each letter that came out as a "?" put back, when exactly one known word fits:
/// "f?r" is "für". `None` when `read` has no "?" among its letters, or none or several words fit.
pub fn known(read: &str) -> Option<String> {
    if !read.contains('?') {
        return None;
    }
    // The marks round a word are not its letters, and neither is the "?" that ends a question. Two
    // words joined by a stroke are looked up each by itself.
    let mut changed = false;
    let parts: Vec<String> = read
        .split_inclusive(|c: char| !c.is_alphanumeric() && c != '?')
        .map(|part| {
            let word = part.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '?');
            let whole = letters_back(word).or_else(|| {
                let bare = word.trim_end_matches('?');
                letters_back(bare).map(|whole| whole + word.get(bare.len()..).unwrap_or_default())
            });
            changed |= whole.is_some();
            whole.map_or_else(|| part.to_owned(), |whole| whole + part.get(word.len()..).unwrap_or_default())
        })
        .collect();
    changed.then(|| parts.concat())
}

/// [`known`] for the letters of one word.
fn letters_back(word: &str) -> Option<String> {
    if !word.contains('?') || !word.chars().any(char::is_alphabetic) {
        return None;
    }
    let letters: Vec<char> = word.chars().collect();
    let like = |known: char, read: char| if read == '?' { !known.is_ascii() } else { read.to_lowercase().eq(std::iter::once(known)) };
    // In capitals when the letters read are; a first letter that was not read stays small.
    let capitals = letters.iter().filter(|c| c.is_alphabetic()).count() > 1 && !letters.iter().any(|c| c.is_lowercase());
    let put = |known: char, read: char| match (read == '?', capitals) {
        (false, _) => read.to_string(),
        (true, true) => known.to_uppercase().to_string(),
        (true, false) => known.to_string(),
    };
    let mut found =
        WORDS.split_whitespace().filter(|known| known.chars().count() == letters.len() && known.chars().zip(&letters).all(|(k, r)| like(k, *r)));
    match (found.next(), found.next()) {
        (Some(one), None) => return Some(one.chars().zip(&letters).map(|(k, r)| put(k, *r)).collect()),
        (Some(_), Some(_)) => return None,
        _ => {}
    }
    if let Some(whole) = ["?j", "?i", "i?", "?"].iter().map(|read| word.replacen(read, "ij", 1)).find(|whole| {
        let small = whole.to_lowercase();
        IJ.split_whitespace().any(|known| known == small)
    }) {
        return Some(whole);
    }
    PARTS.split_whitespace().find_map(|part| {
        let part: Vec<char> = part.chars().collect();
        let at = letters.windows(part.len()).position(|w| w.contains(&'?') && part.iter().zip(w).all(|(k, r)| like(*k, *r)))?;
        let whole =
            letters.iter().enumerate().map(|(i, r)| i.checked_sub(at).and_then(|n| part.get(n)).map_or_else(|| r.to_string(), |k| put(*k, *r)));
        Some(whole.collect())
    })
}

#[cfg(test)]
mod tests {
    use super::known;

    #[test]
    fn a_letter_the_model_does_not_know_is_put_back_in_a_common_word() {
        let all = [("f?r", "für"), ("??n", "één"), ("(v??r", "(vóór"), ("M?nchen,", "München,"), ("F?R", "FÜR"), ("f?r?", "für?")];
        let more = [
            ("vr?i", "vrij"),
            ("Part?jen", "Partijen"),
            ("bli?ft", "blijft"),
            ("Eigent?mer/Owner", "Eigentümer/Owner"),
            ("Hauptstra?en", "Hauptstraßen"),
            ("comp?tentes", "compétentes"),
            ("D?placements:", "Déplacements:"),
            ("l'?cole", "l'école"),
            ("Zur?ckgabe", "Zurückgabe"),
            ("exig?", "exigé"),
            ("?BER", "ÜBER"),
        ];
        for (read, word) in all.into_iter().chain(more) {
            assert_eq!(known(read).as_deref(), Some(word), "{read}");
        }
    }

    #[test]
    fn what_no_single_word_fits_stays_as_it_was_read() {
        for read in ["fur", "waar?", "?", "??", "???", "9219?8", "x?z", "v?r", "?ber?a", "limit?", "sign?", "vers?", "menu?"] {
            assert_eq!(known(read), None, "{read}");
        }
    }
}
