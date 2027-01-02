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

/// `read` with each letter that came out as a "?" put back, when exactly one known word fits:
/// "f?r" is "für". `None` when `read` has no "?" among its letters, or none or several words fit.
pub fn known(read: &str) -> Option<String> {
    // The marks round a word are not its letters, and neither is the "?" that ends a question.
    let edge = |c: char| !c.is_alphanumeric() && c != '?';
    let word = read.trim_matches(edge);
    let of = |word: &str| -> Option<String> {
        if !word.contains('?') || !word.chars().any(char::is_alphabetic) {
            return None;
        }
        let letters: Vec<char> = word.chars().collect();
        let fits = |known: &&str| {
            known.chars().count() == letters.len()
                && known.chars().zip(&letters).all(|(k, r)| if *r == '?' { !k.is_ascii() } else { r.to_lowercase().eq(std::iter::once(k)) })
        };
        let mut found = WORDS.split_whitespace().filter(fits);
        let (one, None) = (found.next()?, found.next()) else { return None };
        // In capitals when the letters read are; a first letter that was not read stays small.
        let capitals = letters.iter().filter(|c| c.is_alphabetic()).count() > 1 && !letters.iter().any(|c| c.is_lowercase());
        Some(
            one.chars()
                .zip(&letters)
                .map(|(k, r)| {
                    if *r != '?' {
                        r.to_string()
                    } else if capitals {
                        k.to_uppercase().to_string()
                    } else {
                        k.to_string()
                    }
                })
                .collect(),
        )
    };
    let (word, whole) = match of(word) {
        Some(whole) => (word, whole),
        None => {
            let word = word.trim_end_matches('?');
            (word, of(word)?)
        }
    };
    Some(read.replacen(word, &whole, 1))
}

#[cfg(test)]
mod tests {
    use super::known;

    #[test]
    fn a_letter_the_model_does_not_know_is_put_back_in_a_common_word() {
        let all = [("f?r", "für"), ("??n", "één"), ("(v??r", "(vóór"), ("M?nchen,", "München,"), ("F?R", "FÜR"), ("f?r?", "für?")];
        for (read, word) in all {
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
