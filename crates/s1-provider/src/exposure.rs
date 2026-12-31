pub const TOOL_EXPOSURE_HEADER: &str = "s1code-tool-exposure";

pub const TOOL_SEARCH: &str = "tool_search";
pub const TOOL_CALL: &str = "tool_call";

pub const DEFERRED_DIRECT_TOOLS: [&str; 3] =
    ["orchestrator_capabilities", "delegate_task", "task_status"];

s1_protocol::string_enum! {
    pub enum ToolExposure {
        Deferred => "deferred",
        DeferredProxy => "deferred-proxy",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_values_are_parsed() {
        assert_eq!(
            ToolExposure::parse("deferred"),
            Some(ToolExposure::Deferred)
        );
        assert_eq!(
            ToolExposure::parse("deferred-proxy"),
            Some(ToolExposure::DeferredProxy)
        );
        assert_eq!(ToolExposure::parse("proxy"), None);
    }
}
