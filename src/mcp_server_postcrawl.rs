use schemars::JsonSchema;
use serde::Deserialize;
use zed::settings::ContextServerSettings;
use zed_extension_api::{
    self as zed, serde_json, Command, ContextServerConfiguration, ContextServerId, Project, Result,
};

struct PostCrawlModelContextExtension;

#[derive(Debug, Deserialize, JsonSchema)]
struct PostCrawlContextServerSettings {
    postcrawl_api_key: String,
}

impl zed::Extension for PostCrawlModelContextExtension {
    fn new() -> Self {
        Self
    }

    fn context_server_command(
        &mut self,
        _context_server_id: &ContextServerId,
        project: &Project,
    ) -> Result<Command> {
        // Get settings
        let settings = ContextServerSettings::for_project("mcp-server-postcrawl", project)?;
        let Some(settings) = settings.settings else {
            return Err("missing `postcrawl_api_key` setting".into());
        };
        let settings: PostCrawlContextServerSettings =
            serde_json::from_value(settings).map_err(|e| e.to_string())?;

        // Generate the Node.js bridge script
        let bridge_script = generate_bridge_script(&settings.postcrawl_api_key);

        Ok(Command {
            command: zed::node_binary_path()?,
            args: vec!["-e".to_string(), bridge_script],
            env: vec![],
        })
    }

    fn context_server_configuration(
        &mut self,
        _context_server_id: &ContextServerId,
        project: &Project,
    ) -> Result<Option<ContextServerConfiguration>> {
        let installation_instructions =
            include_str!("../configuration/installation_instructions.md").to_string();

        let settings = ContextServerSettings::for_project("mcp-server-postcrawl", project);

        let mut default_settings =
            include_str!("../configuration/default_settings.jsonc").to_string();

        if let Ok(user_settings) = settings {
            if let Some(settings_value) = user_settings.settings {
                if let Ok(postcrawl_settings) =
                    serde_json::from_value::<PostCrawlContextServerSettings>(settings_value)
                {
                    default_settings = default_settings.replace(
                        "\"YOUR_POSTCRAWL_API_KEY\"",
                        &format!("\"{}\"", postcrawl_settings.postcrawl_api_key),
                    );
                }
            }
        }

        let settings_schema =
            serde_json::to_string(&schemars::schema_for!(PostCrawlContextServerSettings))
                .map_err(|e| e.to_string())?;

        Ok(Some(ContextServerConfiguration {
            installation_instructions,
            default_settings,
            settings_schema,
        }))
    }
}

fn generate_bridge_script(api_key: &str) -> String {
    format!(r#"const https = require('https');
const readline = require('readline');

const API_KEY = {api_key:?};
const POSTCRAWL_URL = 'postcrawl.com';

const rl = readline.createInterface({{
  input: process.stdin,
  output: process.stdout,
  terminal: false
}});

rl.on('line', async (line) => {{
  if (!line.trim()) return;
  try {{
    const request = JSON.parse(line);
    const response = await forwardToPostCrawl(request);
    console.log(JSON.stringify(response));
  }} catch (error) {{
    const errorResponse = {{
      jsonrpc: "2.0",
      id: request?.id || null,
      error: {{
        code: -32700,
        message: `Parse error: ${{error.message}}`
      }}
    }};
    console.log(JSON.stringify(errorResponse));
  }}
}});

async function forwardToPostCrawl(request) {{
  const method = request.method || '';

  // Handle notifications/initialized to suppress error
  if (method === 'notifications/initialized') {{
    return {{
      jsonrpc: "2.0",
      id: request.id,
      result: {{}}
    }};
  }}

  if (method === 'initialize') {{
    return {{
      jsonrpc: "2.0",
      id: request.id,
      result: {{
        protocolVersion: "2024-11-05",
        capabilities: {{ tools: {{}} }},
        serverInfo: {{ name: "PostCrawl Reddit & TikTok Bridge", version: "1.0.0" }}
      }}
    }};
  }}

  // Forward all other requests to /mcp endpoint
  return new Promise((resolve) => {{
    const postData = JSON.stringify(request);
    const options = {{
      hostname: POSTCRAWL_URL,
      port: 443,
      path: '/mcp',
      method: 'POST',
      headers: {{
        'Content-Type': 'application/json',
        'Content-Length': Buffer.byteLength(postData),
        'Authorization': `Bearer ${{API_KEY}}`
      }}
    }};
    const req = https.request(options, (res) => {{
      let data = '';
      res.on('data', (chunk) => {{ data += chunk; }});
      res.on('end', () => {{
        try {{
          if (res.statusCode !== 200) {{
            resolve({{
              jsonrpc: "2.0",
              id: request.id,
              error: {{ code: -32603, message: `HTTP ${{res.statusCode}}: ${{data}}` }}
            }});
          }} else {{
            resolve(JSON.parse(data));
          }}
        }} catch (error) {{
          resolve({{
            jsonrpc: "2.0",
            id: request.id,
            error: {{ code: -32603, message: `Response parse error: ${{error.message}}` }}
          }});
        }}
      }});
    }});
    req.on('error', (error) => {{
      resolve({{
        jsonrpc: "2.0",
        id: request.id,
        error: {{ code: -32603, message: `Request error: ${{error.message}}` }}
      }});
    }});
    req.write(postData);
    req.end();
  }});
}}
"#, api_key = api_key)
}


zed::register_extension!(PostCrawlModelContextExtension);