//! Fictional listening session for offline UI testing. No network or account access.
use crate::catalog::{Catalog, Item, Kind, Media, Page};

const RECORDS: [(&str, &str, &str); 9] = [
    ("Moonlit Tides", "Mira Vale", "Low Water"),
    ("Coastline", "Radio Courier", "Fast Lane"),
    ("After Bloom", "Elena Cross", "Wild Roses"),
    ("Blue Interval", "The Ellis Quartet", "Night Walk"),
    ("Weightless", "Kori Ito", "Mercury"),
    ("Phase Shift", "Oscillator Club", "Signal Path"),
    ("Under Current", "Sora Bay", "Dive"),
    ("Sunroom", "The Wild Meadow", "Harvest"),
    ("After Hours", "Haze District", "City Lights"),
];
pub fn collection() -> Catalog {
    let mut library = Catalog::default();
    let mut albums = Vec::new();
    let mut artists = Vec::new();
    let mut tracks = Vec::new();
    for (i, (album, artist, lead)) in RECORDS.iter().enumerate() {
        let cover = format!("demo:{i}");
        let album_uri = format!("demo:album:{i}");
        let artist_uri = format!("demo:artist:{i}");
        let record: Media = Item {
            uri: album_uri.clone(),
            kind: Kind::Album,
            title: album.to_string(),
            artist: artist.to_string(),
            image: cover.clone(),
            artist_uri: artist_uri.clone(),
            ..Default::default()
        }
        .into();
        albums.push(record.clone());
        artists.push(
            Item {
                uri: artist_uri.clone(),
                kind: Kind::Artist,
                title: artist.to_string(),
                image: cover.clone(),
                ..Default::default()
            }
            .into(),
        );
        let songs: Vec<Media> = [
            *lead,
            "Slow Motion",
            "Floating",
            "Open Road",
            "Close to You",
            "Summer Air",
            "Echo",
            "Daybreak",
        ]
        .iter()
        .enumerate()
        .map(|(n, title)| {
            Item {
                uri: format!("demo:track:{i}-{n}"),
                title: title.to_string(),
                artist: artist.to_string(),
                album: album.to_string(),
                duration: 160000 + ((7 * i + n * 19) % 100) as u64 * 1000,
                image: cover.clone(),
                album_uri: album_uri.clone(),
                artist_uri: artist_uri.clone(),
                ..Default::default()
            }
            .into()
        })
        .collect();
        tracks.extend_from_slice(&songs);
        library.insert(Page::Open(album_uri), songs);
        library.insert(Page::Open(artist_uri), vec![record]);
    }
    let sequence: Vec<_> = (0..tracks.len())
        .map(|i| tracks[(i * 8 + i / 9) % tracks.len()].clone())
        .collect();
    let mut playlists = vec![];
    for (i, title) in [
        "Late Night Drive",
        "Deep Focus",
        "Sunday Morning",
        "Jazz on Vinyl",
        "Fresh Cuts",
        "On Repeat",
    ]
    .iter()
    .enumerate()
    {
        let uri = format!("demo:playlist:{i}");
        library.insert(
            Page::Open(uri.clone()),
            sequence
                .iter()
                .cycle()
                .skip(i + 1)
                .take(17 + i * 2)
                .cloned()
                .collect(),
        );
        playlists.push(
            Item {
                uri,
                kind: Kind::Playlist,
                title: title.to_string(),
                artist: "You".into(),
                owner: "demo".into(),
                image: format!("demo:{}", [8, 0, 7, 3, 2, 5][i]),
                ..Default::default()
            }
            .into(),
        );
    }
    library.insert(Page::Playlists, playlists);
    library.insert(Page::Artists, artists);
    library.insert(Page::Discover, albums.iter().rev().cloned().collect());
    library.insert(Page::Albums, albums);
    library.insert(Page::Recent, sequence[..18].to_vec());
    library.insert(Page::Liked, sequence.iter().step_by(2).cloned().collect());
    library
}
