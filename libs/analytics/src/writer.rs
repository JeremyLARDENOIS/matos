use std::collections::BTreeMap;

use chrono::NaiveDate;
use object_store_datafusion::{ObjectStoreExt, path::Path};
use parquet::{
    arrow::ArrowWriter,
    basic::{Compression, ZstdLevel},
    file::properties::WriterProperties,
};
use uuid::Uuid;

use crate::{AnalyticsError, Dataset, EventRecord, record::to_batch, schema};

#[derive(Debug, Clone)]
pub struct ParquetEventWriter {
    dataset: Dataset,
}

impl ParquetEventWriter {
    pub fn new(dataset: Dataset) -> Self {
        Self { dataset }
    }

    pub async fn write(&self, records: &[EventRecord]) -> Result<Vec<Path>, AnalyticsError> {
        let mut partitions: BTreeMap<(Uuid, NaiveDate), Vec<&EventRecord>> = BTreeMap::new();
        for record in records {
            partitions
                .entry((record.organization_id, record.date()))
                .or_default()
                .push(record);
        }
        let properties = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build();
        let mut written = Vec::with_capacity(partitions.len());
        for ((organization_id, date), rows) in partitions {
            let target = self
                .dataset
                .partition_path(organization_id, date)
                .join(format!("part-{}.parquet", Uuid::now_v7()));
            let mut buffer = Vec::new();
            let mut writer =
                ArrowWriter::try_new(&mut buffer, schema::schema(), Some(properties.clone()))?;
            writer.write(&to_batch(&rows)?)?;
            writer.close()?;
            self.dataset.store().put(&target, buffer.into()).await?;
            written.push(target);
        }
        Ok(written)
    }
}
