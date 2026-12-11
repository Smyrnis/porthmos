const COMMON: [(u16, &str); 22] = [
    (21, "FTP"),
    (22, "SSH"),
    (25, "SMTP"),
    (53, "DNS"),
    (80, "HTTP"),
    (110, "POP3"),
    (143, "IMAP"),
    (443, "HTTPS"),
    (465, "SMTPS"),
    (587, "SMTP"),
    (993, "IMAPS"),
    (2121, "FTP"),
    (2222, "SSH (alt)"),
    (3306, "MySQL"),
    (5432, "PostgreSQL"),
    (6379, "Redis"),
    (8080, "HTTP"),
    (8081, "HTTP"),
    (8443, "HTTPS"),
    (9200, "Elasticsearch"),
    (11434, "Ollama"),
    (27017, "MongoDB"),
];

pub fn common_use(port: u16) -> Option<&'static str> {
    COMMON.iter().find(|(number, _)| *number == port).map(|(_, name)| *name)
}

#[cfg(test)]
mod tests;
