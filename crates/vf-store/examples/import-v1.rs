//! `VOICEFLOW_DATA_DIR=<dir> cargo run -p vf-store --example import-v1 -- ~/.VoiceFlow/VoiceFlow.db`
//! Imports a v1 database into `<dir>/voiceflow.db` and prints what landed there.

use std::path::PathBuf;
use vf_core::{HistoryQuery, Paths};
use vf_store::Store;

fn main() -> anyhow::Result<()> {
    let v1 = PathBuf::from(std::env::args().nth(1).ok_or_else(|| anyhow::anyhow!("usage: import-v1 <v1 db>"))?);
    let data_dir = std::env::var_os("VOICEFLOW_DATA_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("set VOICEFLOW_DATA_DIR to a scratch directory"))?;
    let paths = Paths::under(data_dir);
    let store = Store::open(&paths.db)?;
    let report = store.import_v1(&v1)?;
    println!("v2 db: {}", paths.db.display());
    println!(
        "report: dictations={} recordings={} segments={} settings_saved={}",
        report.dictations, report.recordings, report.segments, report.settings
    );
    println!("keyring moves: {:?}", report.keyring);

    let recordings = store.recordings()?;
    let mut segments = 0;
    for r in &recordings {
        segments += store.segments(r.id)?.len();
    }
    let dictations = store.list_dictations(&HistoryQuery::default())?.total;
    println!("v2 rows: dictations={dictations} recordings={} segments={segments}", recordings.len());
    println!("providers: {:?}", store.providers()?);
    println!("migrated_from_v1: {:?}", store.meta("migrated_from_v1")?);
    println!("settings: {}", serde_json::to_string(&store.settings()?)?);
    Ok(())
}
