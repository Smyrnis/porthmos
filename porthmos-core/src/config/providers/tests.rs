use porthmos_provider::{ProviderId, ProviderKind};

use super::*;

fn parsed(text: &str) -> (ProviderSettings, Vec<String>) {
    let table: toml::Table = toml::from_str(text).unwrap();
    let mut warnings = Vec::new();
    let settings = providers_from_file(table.get("providers").cloned(), &mut warnings);
    (settings, warnings)
}

fn id(text: &str) -> ProviderId {
    ProviderId::parse(text).unwrap()
}

fn entry(address: &str, runs_here: bool, context_window: u64) -> EndpointSettings {
    EndpointSettings { address: address.to_string(), runs_here, context_window }
}

#[test]
fn local_servers_have_defaults_and_compatible_ones_do_not() {
    let (settings, warnings) = parsed("");

    assert_eq!(settings.get(&id("ollama")), Some(entry("http://localhost:11434", false, 16_384)));
    assert_eq!(settings.get(&id("lmstudio")), Some(entry("http://localhost:1234", false, 16_384)));
    assert_eq!(settings.get(&id("llamacpp")), Some(entry("http://localhost:8080", false, 16_384)));
    assert_eq!(settings.get(&id("compatible:gateway")), None);
    assert_eq!(settings.get(&ProviderKind::Anthropic.into()), None);
    assert_eq!(settings.ids(), [id("ollama"), id("lmstudio"), id("llamacpp")]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn the_tables_load() {
    let (settings, warnings) = parsed(
        "[providers.ollama]\naddress = \" http://127.0.0.1:11500 \"\nruns_here = true\ncontext_window = 32768\n\
         [providers.compatible.gateway]\naddress = \"https://llm.example/v1\"\n\
         [providers.compatible.alpha]\naddress = \"https://alpha.example/v1\"\n",
    );

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.get(&id("ollama")), Some(entry("http://127.0.0.1:11500", true, 32_768)));
    assert_eq!(settings.get(&id("compatible:gateway")), Some(entry("https://llm.example/v1", false, 16_384)));
    assert_eq!(
        settings.ids(),
        [id("ollama"), id("lmstudio"), id("llamacpp"), id("compatible:alpha"), id("compatible:gateway")]
    );
}

#[test]
fn bad_values_fall_back_with_a_warning() {
    let (settings, warnings) = parsed(
        "[providers.ollama]\naddress = \"http://gpu-box:11434\"\nruns_here = true\ncontext_window = 0\n\
         [providers.lmstudio]\nruns_here = \"yes\"\ncontext_window = \"big\"\n\
         [providers.anthropic]\naddress = \"https://elsewhere.example\"\n\
         [providers.compatible.\"bad name\"]\naddress = \"https://x.example/v1\"\n\
         [providers.compatible.nowhere]\nruns_here = true\n\
         [providers.compatible.secret]\naddress = \"https://user:hunter2@x.example/v1\"\n",
    );

    assert_eq!(settings.get(&id("ollama")), Some(entry("http://localhost:11434", false, 16_384)));
    assert_eq!(settings.get(&id("lmstudio")), Some(entry("http://localhost:1234", false, 16_384)));
    assert_eq!(settings.get(&id("compatible:nowhere")), None);
    assert_eq!(settings.get(&id("compatible:secret")), None);
    assert_eq!(settings.ids().len(), 3);
    assert_eq!(warnings.len(), 8, "{warnings:?}");
    assert!(warnings.iter().all(|warning| !warning.contains("hunter2")), "{warnings:?}");

    let (settings, warnings) = parsed("providers = 3\n");
    assert_eq!(settings, ProviderSettings::default());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn a_stored_entry_builds_an_endpoint_and_can_be_removed() {
    let mut settings = ProviderSettings::default();
    let gateway = id("compatible:gateway");

    settings.set(gateway.clone(), entry("https://llm.example/v1", true, 9000));
    settings.set(ProviderKind::OpenAi.into(), entry("https://llm.example/v1", true, 9000));

    let endpoint = settings.endpoint(&gateway).expect("an endpoint");
    assert_eq!((endpoint.address.origin(), endpoint.context_window), ("https://llm.example", 9000));
    assert_eq!(settings.get(&ProviderKind::OpenAi.into()), None);
    settings.set(id("ollama"), entry("http://not-this-computer", true, 9000));
    assert_eq!(settings.endpoint(&id("ollama")), None);

    settings.remove(&gateway);
    settings.remove(&id("ollama"));
    assert_eq!(settings, ProviderSettings::default());
}

#[test]
fn an_address_problem_is_explained_without_echoing_the_address() {
    assert_eq!(address_problem("http://localhost:11434"), None);
    assert_eq!(address_problem("https://llm.example/v1"), None);
    let problems: Vec<String> = [
        "nonsense",
        "ftp://localhost",
        "http://gpu-box:1",
        "https://user:hunter2@x.example",
        "https://x.example?key=hunter2",
    ]
    .iter()
    .map(|address| address_problem(address).expect(address))
    .collect();

    let distinct: std::collections::BTreeSet<&String> = problems.iter().collect();
    assert_eq!(distinct.len(), 5, "{problems:?}");
    assert!(problems.iter().all(|problem| !problem.contains("hunter2") && !problem.is_empty()), "{problems:?}");
}

#[test]
fn only_a_ticked_server_on_this_computer_runs_locally() {
    let mut settings = ProviderSettings::default();
    assert!(!settings.runs_locally(&id("ollama")));

    settings.set(id("ollama"), entry("http://localhost:11434", true, 16_384));
    settings.set(id("compatible:far"), entry("https://llm.example/v1", true, 16_384));

    assert!(settings.runs_locally(&id("ollama")));
    assert!(!settings.runs_locally(&id("compatible:far")));
    assert!(!settings.runs_locally(&ProviderKind::Anthropic.into()));
    assert!(is_this_computer("http://127.0.0.1:8080"));
    assert!(!is_this_computer("https://llm.example"));
    assert!(!is_this_computer("junk"));
}
