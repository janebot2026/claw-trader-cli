use serde::Serialize;

#[derive(Debug)]
pub struct DataError {
    pub message: String,
    pub data: serde_json::Value,
}

impl std::fmt::Display for DataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for DataError {}

pub fn anyhow_with_data(message: impl Into<String>, data: serde_json::Value) -> anyhow::Error {
    anyhow::Error::new(DataError {
        message: message.into(),
        data,
    })
}

#[derive(Serialize)]
pub struct ErrorOut {
    pub error: ErrorBody,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub message: String,
    pub causes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl ErrorOut {
    pub fn from_anyhow(e: &anyhow::Error) -> Self {
        let message = e.to_string();
        let causes = e.chain().skip(1).map(|c| c.to_string()).collect();
        let data = e.downcast_ref::<DataError>().map(|d| d.data.clone());
        Self {
            error: ErrorBody {
                message,
                causes,
                data,
            },
        }
    }
}

pub fn print_output<T: Serialize>(json: bool, v: &T) -> anyhow::Result<()> {
    if json {
        println!("{}", serde_json::to_string(v)?);
    } else {
        println!("{}", serde_json::to_string_pretty(v)?);
    }
    Ok(())
}

pub fn print_json_error(e: &anyhow::Error) {
    let out = ErrorOut::from_anyhow(e);
    println!(
        "{}",
        serde_json::to_string(&out).unwrap_or_else(|_| {
            "{\"error\":{\"message\":\"unknown error\",\"causes\":[]}}".to_string()
        })
    );
}
