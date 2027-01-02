//! Accented letters: the recognition model knows none and reads each as "?". A word with one in it is
//! almost always a common one, so it is looked up among those.

/// Common Dutch, German, French and Spanish words with letters the model doesn't know, in lower case.
const WORDS: &str = "activité activités además algún année années août après aquí artículo artículos así atención aufträge ausschließlich australië \
    autorité autorités avión año años behörde behörden beiträge belgië bestätigt bestätigung beëindigd beëindigen beëindiging \
    beëindigt beïnvloed beïnvloeden bâtiment bâtiments büro café cafés cancelación caraïben caraïbisch caraïbische carrière carrières \
    categorieën categoría cliënt cliënten commerciële compañía complète complètes condición confirmación continuüm coöperatie \
    coöperatief coördinaten coördinatie coördinator coördineren creëert creëren crème crédito curaçao curaçaose código dernière \
    después dirección drieën duración durée dès débito début décembre délivrance délivré délivrée détail détails día días dóór \
    düsseldorf efficiënt efficiënte egoïsme eigentümer eigentümers einschließlich enquête enquêtes enthält envío erhält español \
    española essentiële está están excursión facturación financiële financiën fläche fotografía français française frère früher \
    février führerschein für garantieën garantía gebühr gebühren gecreëerd gemäß geprüft gerät geräte geschäft geschäfte geändert \
    geëist geëiste geïdentificeerd geïllustreerd geïmporteerd geïnd geïnde geïnformeerd geïnstalleerd geïntegreerd geïnteresseerd \
    geïsoleerd geüpdatet größe größer grün grüße général générale gültig gültigkeit habitación hygiëne hèt höhe ideeën indiqué \
    indiquée indiquées indiqués individuële indonesië industrieën información ingrediënten initiële israël italië jardín jährlich \
    jährliche kopieën kopiëren käufer köln können könnte könnten logé länge materiële matériau matériel mañana más mère médico même \
    möchte möchten münchen müssen müsste natürlich naïef ningún niña niñas niño niños numéro numéros née número números nürnberg \
    officiële operación patiënt patiënten país países persönlich persönliche potentiële poëzie première premières privé propriétaire \
    propriétaires propriété près prénom prêt-à-porter próxima próximo prüfung página páginas père période pública público qualité \
    quantité regelmäßig región reservación reçu reçue reëel reële reünie ruïne règlement règlements réalité référence références \
    régulier rückseite schließen schlüssel schön scène según señor señora señores société speciële später straße straßen stück stücke \
    sécurité série también teléfono todavía très tweeën täglich téléphone tête-à-tête ubicación ungültig vacuüm variëren verfügung \
    verkäufer versión verträge verändert veränderung vóór wasserstraße wasserstraßen während würde würden zeeën zulässig zulässige \
    zurück zuständig zuständigen zürich ähnlich änderung änderungen état états été één éénmaal éénmalig éénmalige ééns être österreich \
    última último única únicamente único über überhaupt übersetzung überweisung";

/// Common Dutch words with an ij, which is read as "?j", "i?" or "?" where its dots run together.
const IJ: &str = "afzonderlijk afzonderlijke altijd bedrijf bedrijven begrijpen belangrijk belangrijke bewijs bij bijdrage bijlage bijlagen \
    bijvoorbeeld bijzonder bijzondere blijf blijft blijven daarbij dagelijks dagelijkse duidelijk duidelijke eindelijk feitelijk fijn gebruikelijk \
    gelijk gelijke gezamenlijk gezamenlijke hierbij hij jaarlijks jaarlijkse kijken koninkrijk krijg krijgen krijgt lijn lijst lijsten maandelijks \
    maandelijkse mijn mogelijk mogelijke namelijk natuurlijk onmiddellijk overlijden partij partijen persoonlijk persoonlijke praktijk prijs prijzen \
    redelijk redelijke rijbewijs rijden rijk schrijven schriftelijk schriftelijke termijn termijnen tijd tijdelijk tijdelijke tijdens tijdig \
    uiterlijk verblijf verdrijven verkrijgen verkrijging verwijderen verwijderd vijf vijfde vijftien vijftig vrij vrijdag vrije vrijwaring \
    waarbij wettelijk wettelijke wij wijk wijze wijzigen wijziging wijzigingen zij zijde zijn";

/// Parts of words that tell a longer one's letter: German and the like join them as they please.
const PARTS: &str = "straße prüf änder größ rüst dräng eigentüm gerät behörd ständig gültig mäßig schließ zähl wähl äußer öffn müss könn führ tätig \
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
        ];
        for (read, word) in all.into_iter().chain(more) {
            assert_eq!(known(read).as_deref(), Some(word), "{read}");
        }
    }

    #[test]
    fn what_no_single_word_fits_stays_as_it_was_read() {
        for read in ["fur", "waar?", "?", "??", "???", "9219?8", "x?z", "v?r", "?ber?a"] {
            assert_eq!(known(read), None, "{read}");
        }
    }
}
