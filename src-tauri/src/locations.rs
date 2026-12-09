//! Country / city presets and search-engine location parameters.
//!
//! Google: `gl` + `hl` and, for cities, the `uule` parameter built from the
//! Google Ads canonical location name (e.g. "Istanbul,Istanbul,Turkey").
//! Bing: `cc`, `setlang`, `mkt`. Bing has no URL parameter for cities.
//! Yandex: regional domain + `lr` region id.

use base64::Engine;
use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct Country {
    pub code: &'static str,
    /// English name, used as DataForSEO `location_name` when no city is set.
    pub name: &'static str,
    pub default_lang: &'static str,
    pub bing_mkt: &'static str,
    pub yandex_domain: &'static str,
    /// Yandex Search API `searchType`.
    pub yandex_search_type: &'static str,
    pub yandex_region: Option<u32>,
}

#[derive(Serialize, Clone)]
pub struct City {
    pub country: &'static str,
    pub label: &'static str,
    /// Google Ads / DataForSEO canonical name.
    pub canonical: &'static str,
    pub yandex_region: Option<u32>,
}

pub const COUNTRIES: &[Country] = &[
    Country { code: "TR", name: "Turkey", default_lang: "tr", bing_mkt: "tr-TR", yandex_domain: "yandex.com.tr", yandex_search_type: "SEARCH_TYPE_TR", yandex_region: Some(983) },
    Country { code: "RU", name: "Russia", default_lang: "ru", bing_mkt: "ru-RU", yandex_domain: "yandex.ru", yandex_search_type: "SEARCH_TYPE_RU", yandex_region: Some(225) },
    Country { code: "KZ", name: "Kazakhstan", default_lang: "ru", bing_mkt: "ru-RU", yandex_domain: "yandex.kz", yandex_search_type: "SEARCH_TYPE_KK", yandex_region: Some(159) },
    Country { code: "BY", name: "Belarus", default_lang: "ru", bing_mkt: "ru-RU", yandex_domain: "yandex.by", yandex_search_type: "SEARCH_TYPE_BE", yandex_region: Some(149) },
    Country { code: "AZ", name: "Azerbaijan", default_lang: "az", bing_mkt: "en-WW", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: Some(167) },
    Country { code: "UZ", name: "Uzbekistan", default_lang: "uz", bing_mkt: "en-WW", yandex_domain: "yandex.uz", yandex_search_type: "SEARCH_TYPE_UZ", yandex_region: None },
    Country { code: "US", name: "United States", default_lang: "en", bing_mkt: "en-US", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "GB", name: "United Kingdom", default_lang: "en", bing_mkt: "en-GB", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "DE", name: "Germany", default_lang: "de", bing_mkt: "de-DE", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "NL", name: "Netherlands", default_lang: "nl", bing_mkt: "nl-NL", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "FR", name: "France", default_lang: "fr", bing_mkt: "fr-FR", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "ES", name: "Spain", default_lang: "es", bing_mkt: "es-ES", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "IT", name: "Italy", default_lang: "it", bing_mkt: "it-IT", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "SA", name: "Saudi Arabia", default_lang: "ar", bing_mkt: "ar-SA", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
    Country { code: "AE", name: "United Arab Emirates", default_lang: "ar", bing_mkt: "en-WW", yandex_domain: "yandex.com", yandex_search_type: "SEARCH_TYPE_COM", yandex_region: None },
];

/// City presets. Yandex region ids are only filled in where verified;
/// otherwise the user can type the `lr` value (shown in the Yandex URL after
/// picking a region on yandex.com.tr).
pub const CITIES: &[City] = &[
    City { country: "TR", label: "İstanbul", canonical: "Istanbul,Istanbul,Turkey", yandex_region: Some(11508) },
    City { country: "TR", label: "Ankara", canonical: "Ankara,Ankara,Turkey", yandex_region: Some(11503) },
    City { country: "TR", label: "İzmir", canonical: "Izmir,Izmir,Turkey", yandex_region: Some(11505) },
    City { country: "TR", label: "Antalya", canonical: "Antalya,Antalya,Turkey", yandex_region: None },
    City { country: "TR", label: "Bursa", canonical: "Bursa,Bursa,Turkey", yandex_region: None },
    City { country: "TR", label: "Adana", canonical: "Adana,Adana,Turkey", yandex_region: None },
    City { country: "TR", label: "Konya", canonical: "Konya,Konya,Turkey", yandex_region: None },
    City { country: "TR", label: "Gaziantep", canonical: "Gaziantep,Gaziantep,Turkey", yandex_region: None },
    City { country: "RU", label: "Москва", canonical: "Moscow,Moscow,Russia", yandex_region: Some(213) },
    City { country: "RU", label: "Санкт-Петербург", canonical: "Saint Petersburg,Saint Petersburg,Russia", yandex_region: Some(2) },
    City { country: "KZ", label: "Алматы", canonical: "Almaty,Almaty,Kazakhstan", yandex_region: Some(162) },
    City { country: "BY", label: "Минск", canonical: "Minsk,Minsk,Belarus", yandex_region: Some(157) },
    City { country: "AZ", label: "Bakı", canonical: "Baku,Azerbaijan", yandex_region: Some(10253) },
    City { country: "US", label: "New York", canonical: "New York,New York,United States", yandex_region: None },
    City { country: "GB", label: "London", canonical: "London,England,United Kingdom", yandex_region: None },
    City { country: "DE", label: "Berlin", canonical: "Berlin,Berlin,Germany", yandex_region: None },
];

pub fn country(code: &str) -> &'static Country {
    COUNTRIES.iter().find(|c| c.code.eq_ignore_ascii_case(code)).unwrap_or(&COUNTRIES[0])
}

/// Google `uule` value for a canonical location name ("w+CAIQICI" format).
pub fn google_uule(canonical: &str) -> String {
    const KEY: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let len = canonical.len();
    let key_char = KEY[len % KEY.len()] as char;
    let b64 = base64::engine::general_purpose::STANDARD.encode(canonical.as_bytes());
    format!("w+CAIQICI{key_char}{b64}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uule_known_value() {
        // Widely documented example for "Istanbul,Istanbul,Turkey" (24 chars -> 'Y').
        assert_eq!(google_uule("Istanbul,Istanbul,Turkey"), "w+CAIQICIYSXN0YW5idWwsSXN0YW5idWwsVHVya2V5");
    }
}

/// ISO 3166-1 alpha-3 code (used by Search Console) for the supported countries.
pub fn alpha3(code: &str) -> Option<&'static str> {
    Some(match code.to_uppercase().as_str() {
        "AE" => "ARE", "AZ" => "AZE", "BY" => "BLR", "DE" => "DEU", "ES" => "ESP", "FR" => "FRA", "GB" => "GBR",
        "IT" => "ITA", "KZ" => "KAZ", "NL" => "NLD", "RU" => "RUS", "SA" => "SAU", "TR" => "TUR", "US" => "USA",
        "UZ" => "UZB",
        _ => return None,
    })
}
