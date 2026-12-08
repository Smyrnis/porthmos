use super::{ContainerRef, MAX_CONTAINERS};
use crate::{Privilege, parse::sections};

const VALUE_LIMIT: usize = 64;
const FORMAT: &str = r"{{.ID}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.MemPerc}}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerStat {
    pub id: ContainerRef,
    pub cpu: String,
    pub memory: String,
    pub memory_limit: String,
    pub memory_share: String,
}

pub fn stats_command(privilege: Privilege) -> String {
    format!("{}docker stats --no-stream --no-trunc --format '{FORMAT}' </dev/null", privilege.prefix())
}

fn stat(line: &[u8]) -> Option<ContainerStat> {
    let fields: Vec<&[u8]> = line.split(|byte| *byte == b'\t').collect();
    let [id, cpu, usage, share] = <[&[u8]; 4]>::try_from(fields).ok()?;
    let value = |bytes: &[u8]| sections::text(bytes, VALUE_LIMIT);
    let usage = value(usage)?;
    let (memory, limit) = usage.split_once(" / ")?;
    Some(ContainerStat {
        id: ContainerRef::new(std::str::from_utf8(id).ok()?)?,
        cpu: value(cpu)?,
        memory: memory.to_string(),
        memory_limit: limit.to_string(),
        memory_share: value(share)?,
    })
}

pub fn parse_stats(output: &[u8]) -> Vec<ContainerStat> {
    output.split(|byte| *byte == b'\n').filter_map(stat).take(MAX_CONTAINERS).collect()
}

#[cfg(test)]
mod tests;
