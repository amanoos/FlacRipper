/// One audio track of the sheet: its own file, starting at `INDEX 01 00:00:00`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetTrack {
    pub number: u8,
    /// The FLAC file's name relative to the sheet.
    pub file: String,
    pub title: String,
    pub performer: String,
    /// The table of contents says the track was recorded with pre-emphasis.
    pub pre_emphasis: bool,
}

/// A sheet for one disc whose audio tracks are separate files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub title: String,
    pub performer: String,
    pub genre: Option<String>,
    /// A year or a date, as it is in the metadata.
    pub date: Option<String>,
    /// `(disc, disc_total)`.
    pub disc: Option<(u32, u32)>,
    /// The CDDB disc ID, eight hexadecimal digits.
    pub disc_id: Option<String>,
    /// Name and version of the tool, for the `REM COMMENT`.
    pub tool: String,
    /// Sectors of audio before track 1 that were not ripped (track 1 starts after sector 0).
    pub hidden_start_sectors: u32,
    /// Data tracks of the disc, not ripped.
    pub data_tracks: Vec<u8>,
    pub tracks: Vec<SheetTrack>,
}
