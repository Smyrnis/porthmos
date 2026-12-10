use std::time::Duration;

mod arrange;
mod checks;
mod command;
mod containers;
mod logs;
mod model;
mod parse;
mod ports;
mod probe;
mod rate;
mod services;
#[cfg(test)]
mod testing;

pub use arrange::{Sort, arranged};
pub use checks::{Check, CheckKind, CheckOutcome, check_script, parse_check};
pub use command::{
    CommandError, Nice, SHELL_COMMAND, Signal, change_script, may_signal, renice_command, signal_command,
};
pub use containers::{
    Container, ContainerDetails, ContainerFilter, ContainerRef, ContainerState, ContainerVerb, ContainersSnapshot,
    DockerProblem, MAX_CONTAINERS, ParsedContainers, ParsedInspect, SudoFallback, arranged_containers,
    container_allows, container_command, containers_command, docker_problem, inspect_command, parse_containers,
    parse_inspect, shell_command,
};
pub use containers::{ContainerStat, in_container, parse_stats, stats_command};
pub use containers::{
    DockerTask, MAX_RESOURCES, Resource, ResourceDetail, ResourceDetails, ResourceKind, ResourceList, ResourceRef,
    ResourceVerb, compose_file, docker_task_command, parse_resource_inspect, parse_resources, resource_allows,
    resource_command, resource_inspect_command, resources_command,
};
pub use logs::{
    LineSplitter, LogLevel, LogLine, LogSource, LogSourceError, MAX_INITIAL_LINES, MAX_LOG_LINE_BYTES, detect_level,
    log_script,
};
pub use model::{Cpu, Disk, Host, Interface, Load, Memory, Process, Section, Snapshot, UNKNOWN_UID};
pub use parse::sections::hides_or_reorders_text;
pub use parse::{Parsed, Sample, parse};
pub use ports::{
    MAX_SOCKETS, NetInterface, ParsedPorts, PortsSection, PortsSnapshot, Socket, SocketProtocol, SocketState,
    arranged_sockets, parse_ports, ports_command,
};
pub use probe::{Token, probe_command};
pub use services::{
    ActiveState, BootState, InitSystem, MAX_UNITS, ParsedServices, Privilege, ServiceVerb, ServicesSnapshot,
    StatusFilter, SudoProblem, Unit, UnitName, arranged_units, parse_services, service_command, service_line,
    services_command, status_command, sudo_problem, verb_allowed,
};

pub const POLL_TIMEOUT: Duration = Duration::from_secs(10);
pub const PROCESS_ACTION_MAX_AGE: Duration = Duration::from_secs(30);
pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
pub const MAX_PROCESSES: usize = 200;
pub const MAX_LINE_BYTES: usize = 4096;
