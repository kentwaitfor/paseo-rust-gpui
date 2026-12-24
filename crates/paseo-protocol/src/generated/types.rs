// Generated from @getpaseo/protocol 0.22.4 by tools/protocol-gen. Do not edit.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::wire::{False, Number, True};

/// The Paseo release these messages come from.
pub const PASEO_VERSION: &str = "0.22.4";

crate::wire::tagged_union! {
    pub enum ClientFrame by "type" {
        Ping(Box<WSPingMessage>) = "ping",
        Hello(Box<WSHelloMessage>) = "hello",
        TunnelHello(Box<WSTunnelHelloMessage>) = "tunnel_hello",
        RecordingState(Box<WSRecordingStateMessage>) = "recording_state",
        Session(Box<WSSessionInbound>) = "session",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSPingMessage {
    pub r#type: WSPingMessageType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSHelloMessage {
    pub r#type: WSHelloMessageType,
    #[serde(
        rename = "sessionPermissions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub session_permissions: Option<Vec<DaemonPermission>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routed: Option<bool>,
    #[serde(rename = "hostLink", default, skip_serializing_if = "Option::is_none")]
    pub host_link: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<WSHelloMessageProducer>,
    #[serde(rename = "clientId")]
    pub client_id: String,
    #[serde(rename = "clientType")]
    pub client_type: WSClientType,
    #[serde(rename = "protocolVersion")]
    pub protocol_version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<WSHelloMessageAuth>,
    #[serde(
        rename = "appVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub app_version: Option<String>,
    #[serde(
        rename = "clientInfo",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_info: Option<HelloClientInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<WSHelloMessageCapabilities>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonPermission {
    #[serde(rename = "daemon.read")]
    DaemonRead,
    #[serde(rename = "daemon.manage")]
    DaemonManage,
    #[serde(rename = "tunnel.manage")]
    TunnelManage,
    #[serde(rename = "access.manage")]
    AccessManage,
    #[serde(rename = "workspace.read")]
    WorkspaceRead,
    #[serde(rename = "workspace.write")]
    WorkspaceWrite,
    #[serde(rename = "workspace.manage")]
    WorkspaceManage,
    #[serde(rename = "automation.manage")]
    AutomationManage,
    #[serde(rename = "hub.execute")]
    HubExecute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WSClientType {
    #[serde(rename = "mobile")]
    Mobile,
    #[serde(rename = "browser")]
    Browser,
    #[serde(rename = "cli")]
    Cli,
    #[serde(rename = "mcp")]
    Mcp,
    #[serde(rename = "hub")]
    Hub,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloClientInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<HelloClientPlatform>,
    #[serde(rename = "appKind", default, skip_serializing_if = "Option::is_none")]
    pub app_kind: Option<String>,
    #[serde(rename = "osName", default, skip_serializing_if = "Option::is_none")]
    pub os_name: Option<String>,
    #[serde(rename = "osVersion", default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    #[serde(
        rename = "deviceModel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub device_model: Option<String>,
    #[serde(
        rename = "browserName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub browser_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HelloClientPlatform {
    #[serde(rename = "macos")]
    Macos,
    #[serde(rename = "linux")]
    Linux,
    #[serde(rename = "windows")]
    Windows,
    #[serde(rename = "ios")]
    Ios,
    #[serde(rename = "android")]
    Android,
    #[serde(rename = "web")]
    Web,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationHostCapability {
    #[serde(rename = "supportedCommands")]
    pub supported_commands: Vec<String>,
    /// Paseo reads a missing value as `"browser host"`.
    #[serde(rename = "hostKind", default, skip_serializing_if = "Option::is_none")]
    pub host_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(
        rename = "instanceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub instance_id: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSTunnelHelloMessage {
    pub r#type: WSTunnelHelloMessageType,
    pub ticket: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSRecordingStateMessage {
    pub r#type: WSRecordingStateMessageType,
    #[serde(rename = "isRecording")]
    pub is_recording: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSSessionInbound {
    pub r#type: WSSessionInboundType,
    pub message: SessionInboundMessage,
}

crate::wire::tagged_union! {
    pub enum SessionInboundMessage by "type" {
        DaemonClientsListRequest(Box<DaemonClientsListRequest>) = "daemon.clients.list.request",
        HostsListRequest(Box<HostsListRequest>) = "hosts.list.request",
        HostsAddRequest(Box<HostsAddRequest>) = "hosts.add.request",
        HostsUpdateRequest(Box<HostsUpdateRequest>) = "hosts.update.request",
        HostsRemoveRequest(Box<HostsRemoveRequest>) = "hosts.remove.request",
        HostsLinkOpenRequest(Box<HostsLinkOpenRequest>) = "hosts.link.open.request",
        HostsLinkAckRequest(Box<HostsLinkAck>) = "hosts.link.ack.request",
        HostsRouteOpenRequest(Box<HostsRouteOpenRequest>) = "hosts.route.open.request",
        HostsRouteFrameRequest(Box<HostsRouteFrameRequest>) = "hosts.route.frame.request",
        HostsRouteCloseRequest(Box<HostsRouteCloseRequest>) = "hosts.route.close.request",
        TunnelProvidersListRequest(Box<TunnelProvidersListRequest>) = "tunnel.providers.list.request",
        TunnelExposuresListRequest(Box<TunnelExposuresListRequest>) = "tunnel.exposures.list.request",
        TunnelExposureOpenRequest(Box<TunnelExposureOpenRequest>) = "tunnel.exposure.open.request",
        TunnelExposureCloseRequest(Box<TunnelExposureCloseRequest>) = "tunnel.exposure.close.request",
        McpServerGetStatusRequest(Box<McpServerGetStatusRequest>) = "mcp_server.get_status.request",
        McpServerConfigureRequest(Box<McpServerConfigureRequest>) = "mcp_server.configure.request",
        McpServerAccessListRequest(Box<McpServerAccessListRequest>) = "mcp_server.access.list.request",
        McpServerTokensCreateRequest(Box<McpServerTokensCreateRequest>) = "mcp_server.tokens.create.request",
        McpServerCredentialsRevokeRequest(Box<McpServerCredentialsRevokeRequest>) = "mcp_server.credentials.revoke.request",
        McpServerApprovalsDecideRequest(Box<McpServerApprovalsDecideRequest>) = "mcp_server.approvals.decide.request",
        McpServerApprovalCodesCreateRequest(Box<McpServerApprovalCodesCreateRequest>) = "mcp_server.approval_codes.create.request",
        NetworkTunnelCreateTicketRequest(Box<NetworkTunnelCreateTicketRequest>) = "network.tunnel.create_ticket.request",
        BrowserHostRegisterRequest(Box<BrowserHostRegisterRequest>) = "browser.host.register.request",
        SubscriptionReleaseRequest(Box<SubscriptionReleaseRequest>) = "subscription.release.request",
        SessionEventsSetSubscriptionRequest(Box<SessionEventsSetSubscriptionRequest>) = "session.events.set_subscription.request",
        HubExecutionAgentCreateRequest(Box<HubExecutionAgentCreateRequest>) = "hub.execution.agent.create.request",
        HubExecutionAgentValidateRequest(Box<HubExecutionAgentValidateRequest>) = "hub.execution.agent.validate.request",
        HubExecutionControlRequest(Box<HubExecutionControlRequest>) = "hub.execution.control.request",
        BrowserAutomationExecuteResponse(Box<BrowserAutomationExecuteResponse>) = "browser.automation.execute.response",
        VoiceAudioChunk(Box<VoiceAudioChunkMessage>) = "voice_audio_chunk",
        AbortRequest(Box<AbortRequestMessage>) = "abort_request",
        AudioPlayed(Box<AudioPlayedMessage>) = "audio_played",
        FetchAgentsRequest(Box<FetchAgentsRequestMessage>) = "fetch_agents_request",
        FetchAgentHistoryRequest(Box<FetchAgentHistoryRequestMessage>) = "fetch_agent_history_request",
        FetchRecentProviderSessionsRequest(Box<FetchRecentProviderSessionsRequestMessage>) = "fetch_recent_provider_sessions_request",
        FetchWorkspacesRequest(Box<FetchWorkspacesRequestMessage>) = "fetch_workspaces_request",
        FetchWorkspaceRequest(Box<FetchWorkspaceRequestMessage>) = "fetch_workspace_request",
        ProjectListRequest(Box<ProjectListRequestMessage>) = "project.list.request",
        ProjectSuggestionsRequest(Box<ProjectSuggestionsRequest>) = "project.suggestions.request",
        FetchAgentRequest(Box<FetchAgentRequestMessage>) = "fetch_agent_request",
        DeleteAgentRequest(Box<DeleteAgentRequestMessage>) = "delete_agent_request",
        ArchiveAgentRequest(Box<ArchiveAgentRequestMessage>) = "archive_agent_request",
        AgentUnarchiveRequest(Box<AgentUnarchiveRequestMessage>) = "agent.unarchive.request",
        CloseItemsRequest(Box<CloseItemsRequestMessage>) = "close_items_request",
        UpdateAgentRequest(Box<UpdateAgentRequestMessage>) = "update_agent_request",
        ProjectRenameRequest(Box<ProjectRenameRequest>) = "project.rename.request",
        ProjectIconSetRequest(Box<ProjectIconSetRequest>) = "project.icon.set.request",
        ProjectRemoveRequest(Box<ProjectRemoveRequest>) = "project.remove.request",
        WorkspaceTitleSetRequest(Box<WorkspaceTitleSetRequest>) = "workspace.title.set.request",
        AgentMetadataUpdateRequest(Box<AgentMetadataUpdateRequest>) = "agent.metadata.update.request",
        WorkspaceMetadataUpdateRequest(Box<WorkspaceMetadataUpdateRequest>) = "workspace.metadata.update.request",
        WorkspacePinSetRequest(Box<WorkspacePinSetRequest>) = "workspace.pin.set.request",
        WorkspaceBaseBranchSetRequest(Box<WorkspaceBaseBranchSetRequest>) = "workspace.base_branch.set.request",
        WorkspaceLabelListRequest(Box<WorkspaceLabelListRequest>) = "workspace.label.list.request",
        WorkspaceLabelAssignmentSetRequest(Box<WorkspaceLabelAssignmentSetRequest>) = "workspace.label.assignment.set.request",
        WorkspaceLabelUpdateRequest(Box<WorkspaceLabelUpdateRequest>) = "workspace.label.update.request",
        WorkspaceLabelDeleteRequest(Box<WorkspaceLabelDeleteRequest>) = "workspace.label.delete.request",
        WorkspaceLabelDeleteInspectRequest(Box<WorkspaceLabelDeleteInspectRequest>) = "workspace.label.delete.inspect.request",
        WorkspaceRecoveryInspectRequest(Box<WorkspaceRecoveryInspectRequest>) = "workspace.recovery.inspect.request",
        WorkspaceRecoveryRestoreRequest(Box<WorkspaceRecoveryRestoreRequest>) = "workspace.recovery.restore.request",
        WorkspaceArchiveListRequest(Box<WorkspaceArchiveListRequest>) = "workspace.archive.list.request",
        WorkspaceArchiveUndoRequest(Box<WorkspaceArchiveUndoRequest>) = "workspace.archive.undo.request",
        WorkspaceArchiveInspectRequest(Box<WorkspaceArchiveInspectRequest>) = "workspace.archive.inspect.request",
        SetVoiceMode(Box<SetVoiceModeMessage>) = "set_voice_mode",
        SendAgentMessageRequest(Box<SendAgentMessageRequest>) = "send_agent_message_request",
        AgentProviderSwitchRequest(Box<AgentProviderSwitchRequest>) = "agent.provider.switch.request",
        WaitForFinishRequest(Box<WaitForFinishRequest>) = "wait_for_finish_request",
        DaemonGetStatusRequest(Box<DaemonGetStatusRequest>) = "daemon.get_status.request",
        DaemonTailscaleSetRequest(Box<DaemonTailscaleSetRequest>) = "daemon.tailscale.set.request",
        DaemonGetPairingOfferRequest(Box<DaemonGetPairingOfferRequest>) = "daemon.get_pairing_offer.request",
        DaemonConfigReloadRequest(Box<DaemonConfigReloadRequest>) = "daemon.config.reload.request",
        DaemonAuthPasswordSetRequest(Box<DaemonAuthPasswordSetRequest>) = "daemon.auth.password.set.request",
        HubManagementDaemonConnectRequest(Box<HubManagementDaemonConnectRequest>) = "hub.management.daemon.connect.request",
        HubManagementDaemonGetStatusRequest(Box<HubManagementDaemonGetStatusRequest>) = "hub.management.daemon.get_status.request",
        HubManagementDaemonDisconnectRequest(Box<HubManagementDaemonDisconnectRequest>) = "hub.management.daemon.disconnect.request",
        HubManagementDaemonPermissionsUpdateRequest(Box<HubManagementDaemonPermissionsUpdateRequest>) = "hub.management.daemon.permissions.update.request",
        DiagnosticsRequest(Box<DiagnosticsRequest>) = "diagnostics.request",
        PluginCatalogGetRequest(Box<PluginCatalogGetRequest>) = "plugin.catalog.get.request",
        PluginListRequest(Box<PluginListRequest>) = "plugin.list.request",
        PluginLogsGetRequest(Box<PluginLogsGetRequest>) = "plugin.logs.get.request",
        PluginDirectoryInstallRequest(Box<PluginDirectoryInstallRequest>) = "plugin.directory.install.request",
        PluginDirectoryInspectRequest(Box<PluginDirectoryInspectRequest>) = "plugin.directory.inspect.request",
        PluginSourceInstallRequest(Box<PluginSourceInstallRequest>) = "plugin.source.install.request",
        PluginSourceStatusRequest(Box<PluginSourceStatusRequest>) = "plugin.source.status.request",
        PluginRegistryListRequest(Box<PluginRegistryListRequest>) = "plugin.registry.list.request",
        PluginRegistryGetRequest(Box<PluginRegistryGetRequest>) = "plugin.registry.get.request",
        PluginSourceUpdateRequest(Box<PluginSourceUpdateRequest>) = "plugin.source.update.request",
        PluginSourceUpdatePreviewRequest(Box<PluginUpdatePreviewRequest>) = "plugin.source.update.preview.request",
        PluginSourceUpdateApplyRequest(Box<PluginUpdateApplyRequest>) = "plugin.source.update.apply.request",
        PluginReloadRequest(Box<PluginReloadRequest>) = "plugin.reload.request",
        PluginEnableRequest(Box<PluginEnableRequest>) = "plugin.enable.request",
        PluginDisableRequest(Box<PluginDisableRequest>) = "plugin.disable.request",
        PluginSetRequiredRequest(Box<PluginSetRequiredRequest>) = "plugin.set_required.request",
        PluginRemoveRequest(Box<PluginRemoveRequest>) = "plugin.remove.request",
        PluginRpcInvokeRequest(Box<PluginRpcInvokeRequest>) = "plugin.rpc.invoke.request",
        PluginRpcSubscribeRequest(Box<PluginRpcSubscribeRequest>) = "plugin.rpc.subscribe.request",
        AgentTimelineAppendRequest(Box<AgentTimelineAppendRequest>) = "agent.timeline.append.request",
        AgentSkillsGetStatusRequest(Box<AgentSkillsGetStatusRequest>) = "agent.skills.get_status.request",
        AgentSkillsReconcileRequest(Box<AgentSkillsReconcileRequest>) = "agent.skills.reconcile.request",
        AgentSkillsUninstallRequest(Box<AgentSkillsUninstallRequest>) = "agent.skills.uninstall.request",
        AgentSkillsSaveSelectionRequest(Box<AgentSkillsSaveSelectionRequest>) = "agent.skills.save_selection.request",
        AgentSkillsImportLegacySelectionRequest(Box<AgentSkillsImportLegacySelectionRequest>) = "agent.skills.import_legacy_selection.request",
        GetDaemonConfigRequest(Box<GetDaemonConfigRequestMessage>) = "get_daemon_config_request",
        SetDaemonConfigRequest(Box<SetDaemonConfigRequestMessage>) = "set_daemon_config_request",
        ReadProjectConfigRequest(Box<ReadProjectConfigRequestMessage>) = "read_project_config_request",
        WriteProjectConfigRequest(Box<WriteProjectConfigRequestMessage>) = "write_project_config_request",
        DictationStreamStart(Box<DictationStreamStartMessage>) = "dictation_stream_start",
        DictationStreamChunk(Box<DictationStreamChunkMessage>) = "dictation_stream_chunk",
        DictationStreamFinish(Box<DictationStreamFinishMessage>) = "dictation_stream_finish",
        DictationStreamCancel(Box<DictationStreamCancelMessage>) = "dictation_stream_cancel",
        CreateAgentRequest(Box<CreateAgentRequestMessage>) = "create_agent_request",
        ListProviderModelsRequest(Box<ListProviderModelsRequestMessage>) = "list_provider_models_request",
        ListProviderModesRequest(Box<ListProviderModesRequestMessage>) = "list_provider_modes_request",
        ListProviderFeaturesRequest(Box<ListProviderFeaturesRequestMessage>) = "list_provider_features_request",
        ProviderControlsListRequest(Box<ProviderControlsListRequestMessage>) = "provider.controls.list.request",
        ListAvailableProvidersRequest(Box<ListAvailableProvidersRequestMessage>) = "list_available_providers_request",
        GetProvidersSnapshotRequest(Box<GetProvidersSnapshotRequestMessage>) = "get_providers_snapshot_request",
        RefreshProvidersSnapshotRequest(Box<RefreshProvidersSnapshotRequestMessage>) = "refresh_providers_snapshot_request",
        ProviderDiagnosticRequest(Box<ProviderDiagnosticRequestMessage>) = "provider_diagnostic_request",
        ProviderInstallationInspectRequest(Box<ProviderInstallationInspectRequestMessage>) = "provider.installation.inspect.request",
        ProviderInstallationCheckUpdatesRequest(Box<ProviderInstallationCheckUpdatesRequestMessage>) = "provider.installation.check_updates.request",
        ProviderInstallationUpdateRequest(Box<ProviderInstallationUpdateRequestMessage>) = "provider.installation.update.request",
        ProviderInstallationUpdateSubscribeRequest(Box<ProviderInstallationUpdateSubscribeRequestMessage>) = "provider.installation.update.subscribe.request",
        ProviderUsageListRequest(Box<ProviderUsageListRequestMessage>) = "provider.usage.list.request",
        UsageListReportsRequest(Box<UsageListReportsRequestMessage>) = "usage.list_reports.request",
        ResumeAgentRequest(Box<ResumeAgentRequestMessage>) = "resume_agent_request",
        ImportAgentRequest(Box<ImportAgentRequestMessage>) = "import_agent_request",
        RefreshAgentRequest(Box<RefreshAgentRequestMessage>) = "refresh_agent_request",
        CancelAgentRequest(Box<CancelAgentRequestMessage>) = "cancel_agent_request",
        ShutdownServerRequest(Box<ShutdownServerRequestMessage>) = "shutdown_server_request",
        RestartServerRequest(Box<RestartServerRequestMessage>) = "restart_server_request",
        DaemonUpdateRequest(Box<DaemonUpdateRequestMessage>) = "daemon.update.request",
        FetchAgentTimelineRequest(Box<FetchAgentTimelineRequestMessage>) = "fetch_agent_timeline_request",
        AgentTimelineSearchRequest(Box<AgentTimelineSearchRequestMessage>) = "agent.timeline.search.request",
        AgentTimelineListPromptsRequest(Box<AgentTimelineListPromptsRequestMessage>) = "agent.timeline.list_prompts.request",
        AgentProviderSubagentsListRequest(Box<ProviderSubagentListRequestMessage>) = "agent.provider_subagents.list.request",
        AgentProviderSubagentsArchiveRequest(Box<ProviderSubagentsArchiveRequestMessage>) = "agent.provider_subagents.archive.request",
        AgentBackgroundWorkListRequest(Box<AgentBackgroundWorkListRequestMessage>) = "agent.background_work.list.request",
        AgentBackgroundWorkStopRequest(Box<AgentBackgroundWorkStopRequestMessage>) = "agent.background_work.stop.request",
        AgentQueueSyncRequest(Box<AgentQueueSyncRequestMessage>) = "agent.queue.sync.request",
        WorkspaceArchiveSyncRequest(Box<ArchivedWorkspaceHeadSyncRequestMessage>) = "workspace.archive.sync.request",
        AgentArchiveSyncRequest(Box<ArchivedAgentHeadSyncRequestMessage>) = "agent.archive.sync.request",
        AgentQueueWithdrawRequest(Box<AgentQueueWithdrawRequestMessage>) = "agent.queue.withdraw.request",
        AgentQueuePromoteRequest(Box<AgentQueuePromoteRequestMessage>) = "agent.queue.promote.request",
        AgentProviderSubagentsTimelineGetRequest(Box<ProviderSubagentTimelineRequestMessage>) = "agent.provider_subagents.timeline.get.request",
        AgentTimelineSetSubscriptionRequest(Box<SetAgentTimelineSubscriptionRequestMessage>) = "agent.timeline.set_subscription.request",
        AgentForkContextRequest(Box<AgentForkContextRequestMessage>) = "agent.fork_context.request",
        SetAgentModeRequest(Box<SetAgentModeRequestMessage>) = "set_agent_mode_request",
        SetAgentModelRequest(Box<SetAgentModelRequestMessage>) = "set_agent_model_request",
        SetAgentThinkingRequest(Box<SetAgentThinkingRequestMessage>) = "set_agent_thinking_request",
        SetAgentFeatureRequest(Box<SetAgentFeatureRequestMessage>) = "set_agent_feature_request",
        AgentConfigApplyRequest(Box<AgentConfigApplyRequestMessage>) = "agent.config.apply.request",
        AgentDetachRequest(Box<AgentDetachRequestMessage>) = "agent.detach.request",
        AgentRewindRequest(Box<AgentRewindRequestMessage>) = "agent.rewind.request",
        AgentPermissionResponse(Box<AgentPermissionResponseMessage>) = "agent_permission_response",
        DiffSubscribeRequest(Box<DiffSubscribeRequest>) = "diff.subscribe.request",
        DiffUnsubscribeRequest(Box<DiffUnsubscribeRequest>) = "diff.unsubscribe.request",
        CheckoutStatusRequest(Box<CheckoutStatusRequest>) = "checkout_status_request",
        CheckoutDiffGetRequest(Box<CheckoutDiffGetRequest>) = "checkout.diff.get.request",
        SubscribeCheckoutDiffRequest(Box<SubscribeCheckoutDiffRequest>) = "subscribe_checkout_diff_request",
        UnsubscribeCheckoutDiffRequest(Box<UnsubscribeCheckoutDiffRequest>) = "unsubscribe_checkout_diff_request",
        CheckoutCommitRequest(Box<CheckoutCommitRequest>) = "checkout_commit_request",
        CheckoutMergeRequest(Box<CheckoutMergeRequest>) = "checkout_merge_request",
        CheckoutMergeFromBaseRequest(Box<CheckoutMergeFromBaseRequest>) = "checkout_merge_from_base_request",
        CheckoutPullRequest(Box<CheckoutPullRequest>) = "checkout_pull_request",
        CheckoutPushRequest(Box<CheckoutPushRequest>) = "checkout_push_request",
        CheckoutRefreshRequest(Box<CheckoutRefreshRequest>) = "checkout.refresh.request",
        CheckoutDiscardChangesRequest(Box<CheckoutDiscardChangesRequest>) = "checkout.discard_changes.request",
        CheckoutPrCreateRequest(Box<CheckoutPrCreateRequest>) = "checkout_pr_create_request",
        CheckoutPrMergeRequest(Box<CheckoutPrMergeRequest>) = "checkout_pr_merge_request",
        CheckoutForgeSetAutoMergeRequest(Box<CheckoutForgeSetAutoMergeRequest>) = "checkout.forge.set_auto_merge.request",
        CheckoutGithubSetAutoMergeRequest(Box<CheckoutGithubSetAutoMergeRequest>) = "checkout.github.set_auto_merge.request",
        CheckoutCommitsListRequest(Box<CheckoutCommitsListRequest>) = "checkout.commits.list.request",
        CheckoutWorktreesListRequest(Box<CheckoutWorktreesListRequest>) = "checkout.worktrees.list.request",
        CheckoutCommitsFileDiffRequest(Box<CheckoutCommitFileDiffRequest>) = "checkout.commits.file_diff.request",
        CheckoutForgeGetCheckDetailsRequest(Box<CheckoutForgeGetCheckDetailsRequest>) = "checkout.forge.get_check_details.request",
        CheckoutGithubGetCheckDetailsRequest(Box<CheckoutGithubGetCheckDetailsRequest>) = "checkout.github.get_check_details.request",
        CheckoutPrStatusRequest(Box<CheckoutPrStatusRequest>) = "checkout_pr_status_request",
        PullRequestTimelineRequest(Box<PullRequestTimelineRequest>) = "pull_request_timeline_request",
        CheckoutSwitchBranchRequest(Box<CheckoutSwitchBranchRequest>) = "checkout_switch_branch_request",
        CheckoutRenameBranchRequest(Box<CheckoutRenameBranchRequest>) = "checkout.rename_branch.request",
        StashSaveRequest(Box<StashSaveRequest>) = "stash_save_request",
        StashPopRequest(Box<StashPopRequest>) = "stash_pop_request",
        StashListRequest(Box<StashListRequest>) = "stash_list_request",
        ValidateBranchRequest(Box<ValidateBranchRequest>) = "validate_branch_request",
        BranchSuggestionsRequest(Box<BranchSuggestionsRequest>) = "branch_suggestions_request",
        ForgeSearchRequest(Box<ForgeSearchRequest>) = "forge.search.request",
        GithubSearchRequest(Box<GitHubSearchRequest>) = "github_search_request",
        DirectorySuggestionsRequest(Box<DirectorySuggestionsRequest>) = "directory_suggestions_request",
        PaseoWorktreeListRequest(Box<PaseoWorktreeListRequest>) = "paseo_worktree_list_request",
        PaseoWorktreeArchiveRequest(Box<PaseoWorktreeArchiveRequest>) = "paseo_worktree_archive_request",
        CreatePaseoWorktreeRequest(Box<CreatePaseoWorktreeRequest>) = "create_paseo_worktree_request",
        WorkspaceSetupStatusRequest(Box<WorkspaceSetupStatusRequest>) = "workspace_setup_status_request",
        WorkspaceSetupSubscribeRequest(Box<WorkspaceSetupSubscribeRequest>) = "workspace.setup.subscribe.request",
        WorkspaceSetupRunRequest(Box<WorkspaceSetupRunRequest>) = "workspace.setup.run.request",
        ListAvailableEditorsRequest(Box<LegacyListAvailableEditorsRequest>) = "list_available_editors_request",
        OpenInEditorRequest(Box<LegacyOpenInEditorRequest>) = "open_in_editor_request",
        OpenProjectRequest(Box<OpenProjectRequest>) = "open_project_request",
        ProjectAddRequest(Box<ProjectAddRequest>) = "project.add.request",
        ProjectCreateDirectoryRequest(Box<ProjectCreateDirectoryRequest>) = "project.create_directory.request",
        WorkspaceGithubSearchRepositoriesRequest(Box<WorkspaceGithubSearchRepositoriesRequest>) = "workspace.github.search_repositories.request",
        ProjectGithubCloneRequest(Box<ProjectGithubCloneRequest>) = "project.github.clone.request",
        ArchiveWorkspaceRequest(Box<ArchiveWorkspaceRequest>) = "archive_workspace_request",
        WorkspaceCreateRequest(Box<WorkspaceCreateRequest>) = "workspace.create.request",
        AgentCreateRequest(Box<AgentCreateRequest>) = "agent.create.request",
        CreationSubscribeRequest(Box<CreationSubscribeRequest>) = "creation.subscribe.request",
        WorkspaceClearAttentionRequest(Box<WorkspaceClearAttentionRequest>) = "workspace.clear_attention.request",
        WorkspaceMarkUnreadRequest(Box<WorkspaceMarkUnreadRequest>) = "workspace.mark_unread.request",
        FileExplorerRequest(Box<FileExplorerRequest>) = "file_explorer_request",
        FsFileSubscribeRequest(Box<FileSubscribeRequest>) = "fs.file.subscribe.request",
        FsFileUnsubscribeRequest(Box<FileUnsubscribeRequest>) = "fs.file.unsubscribe.request",
        FsFileWriteRequest(Box<FileWriteRequest>) = "fs.file.write.request",
        FsEntryCreateRequest(Box<FileEntryCreateRequest>) = "fs.entry.create.request",
        FsEntryRenameRequest(Box<FileEntryRenameRequest>) = "fs.entry.rename.request",
        FsEntryDuplicateRequest(Box<FileEntryDuplicateRequest>) = "fs.entry.duplicate.request",
        FsEntryDeleteRequest(Box<FileEntryDeleteRequest>) = "fs.entry.delete.request",
        ProjectIconRequest(Box<ProjectIconRequest>) = "project_icon_request",
        ProjectIconGetRequest(Box<ProjectIconGetRequest>) = "project.icon.get.request",
        FileDownloadTokenRequest(Box<FileDownloadTokenRequest>) = "file_download_token_request",
        FileUploadRequest(Box<FileUploadRequest>) = "file.upload.request",
        ClearAgentAttention(Box<ClearAgentAttentionMessage>) = "clear_agent_attention",
        ClientHeartbeat(Box<ClientHeartbeatMessage>) = "client_heartbeat",
        Ping(Box<PingMessage>) = "ping",
        ListCommandsRequest(Box<ListCommandsRequest>) = "list_commands_request",
        RegisterPushToken(Box<RegisterPushTokenMessage>) = "register_push_token",
        PushUnregisterRequest(Box<PushUnregisterRequest>) = "push.unregister.request",
        ListTerminalsRequest(Box<ListTerminalsRequest>) = "list_terminals_request",
        SubscribeTerminalsRequest(Box<SubscribeTerminalsRequest>) = "subscribe_terminals_request",
        UnsubscribeTerminalsRequest(Box<UnsubscribeTerminalsRequest>) = "unsubscribe_terminals_request",
        CreateTerminalRequest(Box<CreateTerminalRequest>) = "create_terminal_request",
        TerminalRenameRequest(Box<RenameTerminalRequest>) = "terminal.rename.request",
        StartWorkspaceScriptRequest(Box<StartWorkspaceScriptRequest>) = "start_workspace_script_request",
        WorkspaceScriptListRequest(Box<WorkspaceScriptListRequest>) = "workspace.script.list.request",
        WorkspaceScriptStartRequest(Box<WorkspaceScriptStartRequest>) = "workspace.script.start.request",
        WorkspaceScriptStopRequest(Box<WorkspaceScriptStopRequest>) = "workspace.script.stop.request",
        WorkspaceScriptTunnelOpenRequest(Box<WorkspaceScriptTunnelOpenRequest>) = "workspace.script.tunnel.open.request",
        WorkspaceScriptTunnelCloseRequest(Box<WorkspaceScriptTunnelCloseRequest>) = "workspace.script.tunnel.close.request",
        SubscribeTerminalRequest(Box<SubscribeTerminalRequest>) = "subscribe_terminal_request",
        UnsubscribeTerminalRequest(Box<UnsubscribeTerminalRequest>) = "unsubscribe_terminal_request",
        TerminalInput(Box<TerminalInput>) = "terminal_input",
        KillTerminalRequest(Box<KillTerminalRequest>) = "kill_terminal_request",
        CaptureTerminalRequest(Box<CaptureTerminalRequest>) = "capture_terminal_request",
        ChatCreate(Box<ChatCreateRequest>) = "chat/create",
        ChatList(Box<ChatListRequest>) = "chat/list",
        ChatInspect(Box<ChatInspectRequest>) = "chat/inspect",
        ChatDelete(Box<ChatDeleteRequest>) = "chat/delete",
        ChatPost(Box<ChatPostRequest>) = "chat/post",
        ChatRead(Box<ChatReadRequest>) = "chat/read",
        ChatWait(Box<ChatWaitRequest>) = "chat/wait",
        ScheduleCreate(Box<ScheduleCreateRequest>) = "schedule/create",
        ScheduleList(Box<ScheduleListRequest>) = "schedule/list",
        SpeechLocalModelsListRequest(Box<SpeechLocalModelsListRequest>) = "speech.local_models.list.request",
        SpeechLocalModelsDownloadRequest(Box<SpeechLocalModelsDownloadRequest>) = "speech.local_models.download.request",
        SpeechLocalModelsDeleteRequest(Box<SpeechLocalModelsDeleteRequest>) = "speech.local_models.delete.request",
        ScheduleInspect(Box<ScheduleInspectRequest>) = "schedule/inspect",
        ScheduleLogs(Box<ScheduleLogsRequest>) = "schedule/logs",
        SchedulePause(Box<SchedulePauseRequest>) = "schedule/pause",
        ScheduleResume(Box<ScheduleResumeRequest>) = "schedule/resume",
        ScheduleDelete(Box<ScheduleDeleteRequest>) = "schedule/delete",
        ScheduleRunOnce(Box<ScheduleRunOnceRequest>) = "schedule/run-once",
        ScheduleUpdate(Box<ScheduleUpdateRequest>) = "schedule/update",
        LoopRun(Box<LoopRunRequest>) = "loop/run",
        LoopList(Box<LoopListRequest>) = "loop/list",
        LoopInspect(Box<LoopInspectRequest>) = "loop/inspect",
        LoopLogs(Box<LoopLogsRequest>) = "loop/logs",
        LoopStop(Box<LoopStopRequest>) = "loop/stop",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonClientsListRequest {
    pub r#type: DaemonClientsListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observe: Option<bool>,
    #[serde(
        rename = "includeInternal",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_internal: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsListRequest {
    pub r#type: HostsListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observe: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsAddRequest {
    pub r#type: HostsAddRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub input: HostAdd,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostAdd {
    pub connection: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, String>>,
    #[serde(rename = "sourceKey", default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsUpdateRequest {
    pub r#type: HostsUpdateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "registrationId")]
    pub registration_id: String,
    pub patch: HostUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostUpdate {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub label: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    #[serde(
        rename = "replaceIdentity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub replace_identity: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRemoveRequest {
    pub r#type: HostsRemoveRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "registrationId")]
    pub registration_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsLinkOpenRequest {
    pub r#type: HostsLinkOpenRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "channelId")]
    pub channel_id: String,
    #[serde(
        rename = "flowControl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub flow_control: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsLinkAck {
    pub r#type: HostsLinkAckType,
    #[serde(rename = "routeId")]
    pub route_id: String,
    pub sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteOpenRequest {
    pub r#type: HostsRouteOpenRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(rename = "scopeId")]
    pub scope_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteFrameRequest {
    pub r#type: HostsRouteFrameRequestType,
    #[serde(rename = "routeId")]
    pub route_id: String,
    pub data: String,
    pub binary: False,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteCloseRequest {
    pub r#type: HostsRouteCloseRequestType,
    #[serde(rename = "routeId", default, skip_serializing_if = "Option::is_none")]
    pub route_id: Option<String>,
    #[serde(rename = "scopeId", default, skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelProvidersListRequest {
    pub r#type: TunnelProvidersListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposuresListRequest {
    pub r#type: TunnelExposuresListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observe: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureOpenRequest {
    pub r#type: TunnelExposureOpenRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "providerId")]
    pub provider_id: String,
    pub host: String,
    pub port: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureCloseRequest {
    pub r#type: TunnelExposureCloseRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "exposureId")]
    pub exposure_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerGetStatusRequest {
    pub r#type: McpServerGetStatusRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observe: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerConfigureRequest {
    pub r#type: McpServerConfigureRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        rename = "tunnelProviderId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub tunnel_provider_id: Option<Option<String>>,
    #[serde(
        rename = "publicUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub public_url: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<McpServerConfigureAuthPatch>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerConfigureAuthPatch {
    #[serde(
        rename = "bearerTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub bearer_tokens: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<bool>,
    #[serde(
        rename = "defaultPermissions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_permissions: Option<Vec<DaemonPermission>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerAccessListRequest {
    pub r#type: McpServerAccessListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observe: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerTokensCreateRequest {
    pub r#type: McpServerTokensCreateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub label: String,
    pub permissions: Vec<DaemonPermission>,
    #[serde(rename = "expiresAt", default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerCredentialsRevokeRequest {
    pub r#type: McpServerCredentialsRevokeRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "credentialId")]
    pub credential_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApprovalsDecideRequest {
    pub r#type: McpServerApprovalsDecideRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "approvalId")]
    pub approval_id: String,
    pub decision: McpServerApprovalsDecideRequestDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<DaemonPermission>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApprovalCodesCreateRequest {
    pub r#type: McpServerApprovalCodesCreateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub permissions: Vec<DaemonPermission>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkTunnelCreateTicketRequest {
    pub r#type: NetworkTunnelCreateTicketRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserHostRegisterRequest {
    pub r#type: BrowserHostRegisterRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "hostKind")]
    pub host_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(
        rename = "instanceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub instance_id: Option<String>,
    #[serde(rename = "supportedCommands")]
    pub supported_commands: Vec<BrowserHostRegisterRequestSupportedCommandsItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionReleaseRequest {
    pub r#type: SubscriptionReleaseRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionEventsSetSubscriptionRequest {
    pub r#type: SessionEventsSetSubscriptionRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub events: Vec<SessionEventSubscription>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notifications: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionEventSubscription {
    #[serde(rename = "project.update")]
    ProjectUpdate,
    #[serde(rename = "providers_snapshot_update")]
    ProvidersSnapshotUpdate,
    #[serde(rename = "agent_attention_required")]
    AgentAttentionRequired,
    #[serde(rename = "agent_permission_request")]
    AgentPermissionRequest,
    #[serde(rename = "agent_permission_resolved")]
    AgentPermissionResolved,
    #[serde(rename = "checkout_status_update")]
    CheckoutStatusUpdate,
    #[serde(rename = "script_status_update")]
    ScriptStatusUpdate,
    #[serde(rename = "workspace_setup_progress")]
    WorkspaceSetupProgress,
    #[serde(rename = "agent.provider_subagents.update")]
    AgentProviderSubagentsUpdate,
    #[serde(rename = "agent.background_work.update")]
    AgentBackgroundWorkUpdate,
    #[serde(rename = "terminal_attention_required")]
    TerminalAttentionRequired,
    #[serde(rename = "plugin.notification")]
    PluginNotification,
    #[serde(rename = "status.server_info")]
    StatusServerInfo,
    #[serde(rename = "status.daemon_config_changed")]
    StatusDaemonConfigChanged,
    #[serde(rename = "status.plugin_catalog_changed")]
    StatusPluginCatalogChanged,
    #[serde(rename = "status.plugin_settings_changed")]
    StatusPluginSettingsChanged,
    #[serde(rename = "status.usage_report_changed")]
    StatusUsageReportChanged,
    #[serde(rename = "activity_log")]
    ActivityLog,
    #[serde(rename = "hub.execution.agent.update")]
    HubExecutionAgentUpdate,
    #[serde(rename = "hub.execution.agent.stream")]
    HubExecutionAgentStream,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequest {
    pub r#type: HubExecutionAgentCreateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "executionId")]
    pub execution_id: String,
    pub provider: String,
    pub cwd: String,
    pub prompt: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "toolPolicy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub tool_policy: Option<HubExecutionAgentCreateRequestToolPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
    #[serde(
        rename = "mcpServers",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub mcp_servers: Option<IndexMap<String, HubExecutionAgentCreateRequestMcpServersValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<CreateAgentWorktreeTarget>,
}

crate::wire::tagged_union! {
    pub enum CreateAgentWorktreeTarget by "mode" {
        BranchOff(Box<CreateAgentWorktreeTargetBranchOff>) = "branch-off",
        CheckoutBranch(Box<CreateAgentWorktreeTargetCheckoutBranch>) = "checkout-branch",
        CheckoutPr(Box<CreateAgentWorktreeTargetCheckoutPr>) = "checkout-pr",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentValidateRequest {
    pub r#type: HubExecutionAgentValidateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionControlRequest {
    pub r#type: HubExecutionControlRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "executionId")]
    pub execution_id: String,
    pub action: HubExecutionControlAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HubExecutionControlAction {
    #[serde(rename = "interrupt")]
    Interrupt,
    #[serde(rename = "archive")]
    Archive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationExecuteResponse {
    pub r#type: BrowserAutomationExecuteResponseType,
    pub payload: BrowserAutomationExecuteResponsePayload,
}

crate::wire::tagged_union! {
    pub enum BrowserAutomationResult by "command" {
        ListTabs(Box<BrowserAutomationListTabsResult>) = "list_tabs",
        NewTab(Box<BrowserAutomationNewTabResult>) = "new_tab",
        Snapshot(Box<BrowserAutomationSnapshotResult>) = "snapshot",
        Click(Box<BrowserAutomationClickResult>) = "click",
        Fill(Box<BrowserAutomationFillResult>) = "fill",
        Wait(Box<BrowserAutomationWaitResult>) = "wait",
        Type(Box<BrowserAutomationTypeResult>) = "type",
        Keypress(Box<BrowserAutomationKeypressResult>) = "keypress",
        Navigate(Box<BrowserAutomationNavigateResult>) = "navigate",
        Back(Box<BrowserAutomationBackResult>) = "back",
        Forward(Box<BrowserAutomationForwardResult>) = "forward",
        Reload(Box<BrowserAutomationReloadResult>) = "reload",
        Screenshot(Box<BrowserAutomationScreenshotResult>) = "screenshot",
        Upload(Box<BrowserAutomationUploadResult>) = "upload",
        Select(Box<BrowserAutomationSelectResult>) = "select",
        Hover(Box<BrowserAutomationHoverResult>) = "hover",
        Drag(Box<BrowserAutomationDragResult>) = "drag",
        Logs(Box<BrowserAutomationLogsResult>) = "logs",
        Evaluate(Box<BrowserAutomationEvaluateResult>) = "evaluate",
        Scroll(Box<BrowserAutomationScrollResult>) = "scroll",
        Resize(Box<BrowserAutomationResizeResult>) = "resize",
        CloseTab(Box<BrowserAutomationCloseTabResult>) = "close_tab",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationListTabsResult {
    pub command: BrowserAutomationListTabsResultCommand,
    pub tabs: Vec<BrowserAutomationTabInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationTabInfo {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    pub url: String,
    pub title: String,
    /// Paseo reads a missing value as `false`.
    #[serde(rename = "isActive", default, skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(rename = "isLoading", default, skip_serializing_if = "Option::is_none")]
    pub is_loading: Option<bool>,
    #[serde(rename = "canGoBack", default, skip_serializing_if = "Option::is_none")]
    pub can_go_back: Option<bool>,
    #[serde(
        rename = "canGoForward",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub can_go_forward: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNewTabResult {
    pub command: BrowserAutomationNewTabResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSnapshotResult {
    pub command: BrowserAutomationSnapshotResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    pub url: String,
    pub title: String,
    pub format: BrowserAutomationSnapshotResultFormat,
    pub snapshot: String,
    pub truncated: bool,
    pub stats: BrowserAutomationSnapshotStats,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSnapshotStats {
    #[serde(rename = "nodeCount")]
    pub node_count: i64,
    #[serde(rename = "refCount")]
    pub ref_count: i64,
    #[serde(rename = "textLength")]
    pub text_length: i64,
    #[serde(
        rename = "iframeCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub iframe_count: Option<i64>,
    #[serde(rename = "maxDepth", default, skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationClickResult {
    pub command: BrowserAutomationClickResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationFillResult {
    pub command: BrowserAutomationFillResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationWaitResult {
    pub command: BrowserAutomationWaitResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub matched: BrowserAutomationWaitResultMatched,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationTypeResult {
    pub command: BrowserAutomationTypeResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationKeypressResult {
    pub command: BrowserAutomationKeypressResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNavigateResult {
    pub command: BrowserAutomationNavigateResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationBackResult {
    pub command: BrowserAutomationBackResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationForwardResult {
    pub command: BrowserAutomationForwardResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationReloadResult {
    pub command: BrowserAutomationReloadResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationScreenshotResult {
    pub command: BrowserAutomationScreenshotResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(rename = "mimeType")]
    pub mime_type: BrowserAutomationScreenshotResultMimeType,
    #[serde(rename = "dataBase64")]
    pub data_base64: String,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationUploadResult {
    pub command: BrowserAutomationUploadResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    #[serde(rename = "filePaths")]
    pub file_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSelectResult {
    pub command: BrowserAutomationSelectResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationHoverResult {
    pub command: BrowserAutomationHoverResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationDragResult {
    pub command: BrowserAutomationDragResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(rename = "sourceRef")]
    pub source_ref: String,
    #[serde(rename = "targetRef")]
    pub target_ref: String,
    #[serde(rename = "sourceX", default, skip_serializing_if = "Option::is_none")]
    pub source_x: Option<Number>,
    #[serde(rename = "sourceY", default, skip_serializing_if = "Option::is_none")]
    pub source_y: Option<Number>,
    #[serde(rename = "targetX", default, skip_serializing_if = "Option::is_none")]
    pub target_x: Option<Number>,
    #[serde(rename = "targetY", default, skip_serializing_if = "Option::is_none")]
    pub target_y: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationLogsResult {
    pub command: BrowserAutomationLogsResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub console: Vec<BrowserAutomationConsoleLogEntry>,
    pub network: Vec<BrowserAutomationNetworkLogEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationConsoleLogEntry {
    pub level: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    pub timestamp: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNetworkLogEntry {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(rename = "startTime")]
    pub start_time: Number,
    pub duration: Number,
    #[serde(
        rename = "transferSize",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub transfer_size: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationEvaluateResult {
    pub command: BrowserAutomationEvaluateResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(rename = "resultJson")]
    pub result_json: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationScrollResult {
    pub command: BrowserAutomationScrollResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(rename = "deltaX")]
    pub delta_x: Number,
    #[serde(rename = "deltaY")]
    pub delta_y: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationResizeResult {
    pub command: BrowserAutomationResizeResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationCloseTabResult {
    pub command: BrowserAutomationCloseTabResultCommand,
    #[serde(rename = "browserId")]
    pub browser_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationDialogEvent {
    pub r#type: BrowserAutomationDialogEventType,
    pub message: String,
    #[serde(
        rename = "defaultValue",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_value: Option<String>,
    pub action: BrowserAutomationDialogEventAction,
    #[serde(
        rename = "promptText",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub prompt_text: Option<String>,
    pub timestamp: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationError {
    pub code: BrowserAutomationErrorCode,
    pub message: String,
    /// Paseo reads a missing value as `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserAutomationErrorCode {
    #[serde(rename = "browser_disabled")]
    BrowserDisabled,
    #[serde(rename = "browser_no_host")]
    BrowserNoHost,
    #[serde(rename = "browser_tab_not_found")]
    BrowserTabNotFound,
    #[serde(rename = "browser_tab_closed")]
    BrowserTabClosed,
    #[serde(rename = "browser_timeout")]
    BrowserTimeout,
    #[serde(rename = "screenshot_no_frame")]
    ScreenshotNoFrame,
    #[serde(rename = "browser_denied")]
    BrowserDenied,
    #[serde(rename = "browser_unsupported")]
    BrowserUnsupported,
    #[serde(rename = "browser_stale_ref")]
    BrowserStaleRef,
    #[serde(rename = "browser_unknown_error")]
    BrowserUnknownError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceAudioChunkMessage {
    pub r#type: VoiceAudioChunkMessageType,
    pub audio: String,
    pub format: String,
    #[serde(rename = "isLast")]
    pub is_last: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AbortRequestMessage {
    pub r#type: AbortRequestMessageType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioPlayedMessage {
    pub r#type: AudioPlayedMessageType,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsRequestMessage {
    pub r#type: FetchAgentsRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<FetchAgentsRequestMessageScope>,
    #[serde(
        rename = "includeBackground",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_background: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<FetchAgentsRequestMessageFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<FetchAgentsRequestMessageOrder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<Vec<FetchAgentsRequestMessageSortItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<FetchAgentsRequestMessagePage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<FetchAgentsRequestMessageSubscribe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<FetchAgentsRequestMessageSync>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentStatus {
    #[serde(rename = "initializing")]
    Initializing,
    #[serde(rename = "idle")]
    Idle,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "closed")]
    Closed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentHistoryRequestMessage {
    pub r#type: FetchAgentHistoryRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<FetchAgentsRequestMessageFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<Vec<FetchAgentHistoryRequestMessageSortItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<FetchAgentHistoryRequestMessagePage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchRecentProviderSessionsRequestMessage {
    pub r#type: FetchRecentProviderSessionsRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesRequestMessage {
    #[serde(
        rename = "includeBackground",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_background: Option<bool>,
    pub r#type: FetchWorkspacesRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<FetchWorkspacesRequestMessageFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<Vec<FetchWorkspacesRequestMessageSortItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<FetchWorkspacesRequestMessagePage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<FetchWorkspacesRequestMessageSubscribe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<FetchAgentsRequestMessageSync>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspaceRequestMessage {
    pub r#type: FetchWorkspaceRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectListRequestMessage {
    pub r#type: ProjectListRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<FetchAgentsRequestMessageSync>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSuggestionsRequest {
    pub r#type: ProjectSuggestionsRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentRequestMessage {
    pub r#type: FetchAgentRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeleteAgentRequestMessage {
    pub r#type: DeleteAgentRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveAgentRequestMessage {
    pub r#type: ArchiveAgentRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUnarchiveRequestMessage {
    pub r#type: AgentUnarchiveRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloseItemsRequestMessage {
    pub r#type: CloseItemsRequestMessageType,
    /// Paseo reads a missing value as `[]`.
    #[serde(rename = "agentIds", default, skip_serializing_if = "Option::is_none")]
    pub agent_ids: Option<Vec<String>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(
        rename = "terminalIds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminal_ids: Option<Vec<String>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateAgentRequestMessage {
    pub r#type: UpdateAgentRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRenameRequest {
    pub r#type: ProjectRenameRequestType,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "customName", deserialize_with = "crate::wire::required")]
    pub custom_name: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconSetRequest {
    pub r#type: ProjectIconSetRequestType,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub source: ProjectIconSource,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

crate::wire::tagged_union! {
    pub enum ProjectIconSource by "type" {
        Automatic(Box<ProjectIconSourceAutomatic>) = "automatic",
        Upload(Box<ProjectIconSourceUpload>) = "upload",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRemoveRequest {
    pub r#type: ProjectRemoveRequestType,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTitleSetRequest {
    pub r#type: WorkspaceTitleSetRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMetadataUpdateRequest {
    pub r#type: AgentMetadataUpdateRequestType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub patch: IndexMap<String, Value>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMetadataUpdateRequest {
    pub r#type: WorkspaceMetadataUpdateRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub patch: IndexMap<String, Value>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePinSetRequest {
    pub r#type: WorkspacePinSetRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub pinned: bool,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceBaseBranchSetRequest {
    pub r#type: WorkspaceBaseBranchSetRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "baseRef")]
    pub base_ref: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListRequest {
    pub r#type: WorkspaceLabelListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<WorkspaceLabelListRequestSubscribe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<WorkspaceLabelListRequestSync>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelAssignmentSetRequest {
    pub r#type: WorkspaceLabelAssignmentSetRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub label: WorkspaceLabelDefinition,
    pub assigned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDefinition {
    pub name: String,
    pub color: WorkspaceLabelColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceLabelColor {
    #[serde(rename = "violet")]
    Violet,
    #[serde(rename = "sky")]
    Sky,
    #[serde(rename = "emerald")]
    Emerald,
    #[serde(rename = "orange")]
    Orange,
    #[serde(rename = "pink")]
    Pink,
    #[serde(rename = "indigo")]
    Indigo,
    #[serde(rename = "teal")]
    Teal,
    #[serde(rename = "red")]
    Red,
    #[serde(rename = "amber")]
    Amber,
    #[serde(rename = "blue")]
    Blue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelUpdateRequest {
    pub r#type: WorkspaceLabelUpdateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub name: String,
    #[serde(rename = "newName", default, skip_serializing_if = "Option::is_none")]
    pub new_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<WorkspaceLabelColor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDeleteRequest {
    pub r#type: WorkspaceLabelDeleteRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDeleteInspectRequest {
    pub r#type: WorkspaceLabelDeleteInspectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryInspectRequest {
    pub r#type: WorkspaceRecoveryInspectRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryRestoreRequest {
    pub r#type: WorkspaceRecoveryRestoreRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveListRequest {
    pub r#type: WorkspaceArchiveListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub limit: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(
        rename = "includeBackground",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_background: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<WorkspaceArchiveListRequestBefore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveUndoRequest {
    pub r#type: WorkspaceArchiveUndoRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveInspectRequest {
    pub r#type: WorkspaceArchiveInspectRequestType,
    #[serde(rename = "workspaceIds")]
    pub workspace_ids: Vec<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetVoiceModeMessage {
    pub r#type: SetVoiceModeMessageType,
    pub enabled: bool,
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendAgentMessageRequest {
    pub r#type: SendAgentMessageRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub text: String,
    #[serde(
        rename = "sourceAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_agent_id: Option<String>,
    #[serde(
        rename = "sourceAgentServerId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_agent_server_id: Option<String>,
    #[serde(
        rename = "sessionMode",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub session_mode: Option<String>,
    #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(
        rename = "activeTurnBehavior",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub active_turn_behavior: Option<AgentActiveTurnBehavior>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<SendAgentMessageRequestImagesItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentActiveTurnBehavior {
    #[serde(rename = "interrupt")]
    Interrupt,
    #[serde(rename = "steer")]
    Steer,
    #[serde(rename = "queue")]
    Queue,
}

crate::wire::tagged_union! {
    pub enum AgentAttachment by "type" {
        ForgeChangeRequest(Box<ForgeChangeRequestAttachment>) = "forge_change_request",
        ForgeIssue(Box<ForgeIssueAttachment>) = "forge_issue",
        GithubPr(Box<GitHubPrAttachment>) = "github_pr",
        GithubIssue(Box<GitHubIssueAttachment>) = "github_issue",
        Text(Box<AgentAttachmentText>) = "text",
        Review(Box<ReviewAttachment>) = "review",
        UploadedFile(Box<UploadedFileAttachment>) = "uploaded_file",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeChangeRequestAttachment {
    pub r#type: ForgeChangeRequestAttachmentType,
    #[serde(rename = "mimeType")]
    pub mime_type: ForgeChangeRequestAttachmentMimeType,
    /// Paseo reads a missing value as `"github"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    pub number: i64,
    pub title: String,
    pub url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub body: Option<Option<String>>,
    #[serde(
        rename = "projectPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_path: Option<String>,
    #[serde(
        rename = "baseRefName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_name: Option<Option<String>>,
    #[serde(
        rename = "headRefName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub head_ref_name: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeIssueAttachment {
    pub r#type: ForgeIssueAttachmentType,
    #[serde(rename = "mimeType")]
    pub mime_type: ForgeIssueAttachmentMimeType,
    /// Paseo reads a missing value as `"github"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    pub number: i64,
    pub title: String,
    pub url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub body: Option<Option<String>>,
    #[serde(
        rename = "projectPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitHubPrAttachment {
    pub r#type: GitHubPrAttachmentType,
    #[serde(rename = "mimeType")]
    pub mime_type: GitHubPrAttachmentMimeType,
    pub number: i64,
    pub title: String,
    pub url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub body: Option<Option<String>>,
    #[serde(
        rename = "baseRefName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_name: Option<Option<String>>,
    #[serde(
        rename = "headRefName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub head_ref_name: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitHubIssueAttachment {
    pub r#type: GitHubIssueAttachmentType,
    #[serde(rename = "mimeType")]
    pub mime_type: GitHubIssueAttachmentMimeType,
    pub number: i64,
    pub title: String,
    pub url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub body: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalResourceAttachmentMetadata {
    pub provider: String,
    #[serde(rename = "providerLabel")]
    pub provider_label: String,
    #[serde(rename = "resourceType")]
    pub resource_type: String,
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewAttachment {
    pub r#type: ReviewAttachmentType,
    #[serde(rename = "mimeType")]
    pub mime_type: ReviewAttachmentMimeType,
    pub cwd: String,
    pub mode: ReviewAttachmentMode,
    #[serde(
        rename = "baseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref: Option<Option<String>>,
    pub comments: Vec<ReviewAttachmentComment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewAttachmentComment {
    #[serde(rename = "filePath")]
    pub file_path: String,
    pub side: ReviewAttachmentCommentSide,
    #[serde(rename = "lineNumber")]
    pub line_number: i64,
    pub body: String,
    pub context: ReviewAttachmentCommentContext,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewAttachmentContextLine {
    #[serde(rename = "oldLineNumber", deserialize_with = "crate::wire::required")]
    pub old_line_number: Option<i64>,
    #[serde(rename = "newLineNumber", deserialize_with = "crate::wire::required")]
    pub new_line_number: Option<i64>,
    pub r#type: ReviewAttachmentContextLineType,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UploadedFileAttachment {
    pub r#type: UploadedFileAttachmentType,
    pub id: String,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub size: i64,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<UploadedFileAttachmentRole>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentProviderSwitchRequest {
    pub r#type: AgentProviderSwitchRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub provider: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "modeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub mode_id: Option<Option<String>>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
    pub text: String,
    #[serde(rename = "messageId")]
    pub message_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<SendAgentMessageRequestImagesItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
    #[serde(
        rename = "activeTurnBehavior",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub active_turn_behavior: Option<AgentProviderSwitchRequestActiveTurnBehavior>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaitForFinishRequest {
    pub r#type: WaitForFinishRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "timeoutMs", default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusRequest {
    pub r#type: DaemonGetStatusRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "includeProviders",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_providers: Option<bool>,
    #[serde(
        rename = "forceRefresh",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub force_refresh: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonTailscaleSetRequest {
    pub r#type: DaemonTailscaleSetRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetPairingOfferRequest {
    pub r#type: DaemonGetPairingOfferRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonConfigReloadRequest {
    pub r#type: DaemonConfigReloadRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonAuthPasswordSetRequest {
    pub r#type: DaemonAuthPasswordSetRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub password: Option<String>,
    #[serde(
        rename = "currentPassword",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub current_password: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonConnectRequest {
    pub r#type: HubManagementDaemonConnectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "hubUrl")]
    pub hub_url: String,
    pub token: String,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<DaemonPermission>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonGetStatusRequest {
    pub r#type: HubManagementDaemonGetStatusRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonDisconnectRequest {
    pub r#type: HubManagementDaemonDisconnectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonPermissionsUpdateRequest {
    pub r#type: HubManagementDaemonPermissionsUpdateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Vec<DaemonPermission>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke: Option<Vec<DaemonPermission>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticsRequest {
    pub r#type: DiagnosticsRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginCatalogGetRequest {
    pub r#type: PluginCatalogGetRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "cachedClientBundles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cached_client_bundles: Option<Vec<PluginCatalogGetRequestCachedClientBundlesItem>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListRequest {
    pub r#type: PluginListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginLogsGetRequest {
    pub r#type: PluginLogsGetRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDirectoryInstallRequest {
    pub r#type: PluginDirectoryInstallRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDirectoryInspectRequest {
    pub r#type: PluginDirectoryInspectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceInstallRequest {
    pub r#type: PluginSourceInstallRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(
        rename = "pluginPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub plugin_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceStatusRequest {
    pub r#type: PluginSourceStatusRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryListRequest {
    pub r#type: PluginRegistryListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryGetRequest {
    pub r#type: PluginRegistryGetRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceUpdateRequest {
    pub r#type: PluginSourceUpdateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdatePreviewRequest {
    pub r#type: PluginUpdatePreviewRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<PluginUpdateSelection>,
}

crate::wire::tagged_union! {
    pub enum PluginUpdateSelection by "kind" {
        Git(Box<PluginUpdateSelectionGit>) = "git",
        Npm(Box<PluginUpdateSelectionNpm>) = "npm",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateApplyRequest {
    pub r#type: PluginUpdateApplyRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub proposals: Vec<PluginUpdateProposal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateProposal {
    pub id: String,
    pub expected: PluginUpdateProposalExpected,
    pub target: PluginUpdateTarget,
}

crate::wire::tagged_union! {
    pub enum PluginSourceIdentity by "kind" {
        Directory(Box<PluginSourceIdentityDirectory>) = "directory",
        Git(Box<PluginSourceIdentityGit>) = "git",
        Npm(Box<PluginSourceIdentityNpm>) = "npm",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryIdentity {
    pub url: String,
    pub id: String,
}

crate::wire::tagged_union! {
    pub enum PluginUpdateTarget by "kind" {
        Git(Box<PluginUpdateTargetGit>) = "git",
        Npm(Box<PluginUpdateTargetNpm>) = "npm",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginReloadRequest {
    pub r#type: PluginReloadRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginEnableRequest {
    pub r#type: PluginEnableRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDisableRequest {
    pub r#type: PluginDisableRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSetRequiredRequest {
    pub r#type: PluginSetRequiredRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRemoveRequest {
    pub r#type: PluginRemoveRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcInvokeRequest {
    pub r#type: PluginRpcInvokeRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    pub method: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub input: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcSubscribeRequest {
    pub r#type: PluginRpcSubscribeRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    pub method: String,
    pub input: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineAppendRequest {
    pub r#type: AgentTimelineAppendRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub item: AgentTimelineAppendRequestItem,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsGetStatusRequest {
    pub r#type: AgentSkillsGetStatusRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsReconcileRequest {
    pub r#type: AgentSkillsReconcileRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsUninstallRequest {
    pub r#type: AgentSkillsUninstallRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsSaveSelectionRequest {
    pub r#type: AgentSkillsSaveSelectionRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub selection: AgentSkillSelection,
    #[serde(
        rename = "confirmedRemovals",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub confirmed_removals: Option<Vec<String>>,
}

crate::wire::tagged_union! {
    pub enum AgentSkillSelection by "mode" {
        All(Box<AgentSkillSelectionAll>) = "all",
        Custom(Box<AgentSkillSelectionCustom>) = "custom",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsImportLegacySelectionRequest {
    pub r#type: AgentSkillsImportLegacySelectionRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub selection: AgentSkillSelection,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetDaemonConfigRequestMessage {
    pub r#type: GetDaemonConfigRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetDaemonConfigRequestMessage {
    pub r#type: SetDaemonConfigRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub config: MutableDaemonConfigPatch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<MutableDaemonConfigPatchRelay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<MutableDaemonConfigPatchMcp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<MutableDaemonToolsConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<MutableDaemonConfigPatchUsage>,
    #[serde(
        rename = "browserTools",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub browser_tools: Option<MutableDaemonConfigPatchBrowserTools>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<IndexMap<String, MutableDaemonConfigPatchProvidersValue>>,
    #[serde(
        rename = "removeProviders",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub remove_providers: Option<Vec<String>>,
    #[serde(
        rename = "metadataGeneration",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub metadata_generation: Option<MutableDaemonConfigPatchMetadataGeneration>,
    #[serde(
        rename = "autoArchiveAfterMerge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_archive_after_merge: Option<bool>,
    #[serde(
        rename = "enableTerminalAgentHooks",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub enable_terminal_agent_hooks: Option<bool>,
    #[serde(
        rename = "idleRuntimeCleanup",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub idle_runtime_cleanup: Option<bool>,
    #[serde(
        rename = "resumeOnStartup",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub resume_on_startup: Option<bool>,
    #[serde(
        rename = "resumePrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub resume_prompt: Option<String>,
    #[serde(
        rename = "appendSystemPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub append_system_prompt: Option<String>,
    #[serde(
        rename = "terminalProfiles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminal_profiles: Option<Vec<TerminalProfile>>,
    #[serde(
        rename = "agentProfiles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_profiles: Option<Vec<AgentProfile>>,
    #[serde(
        rename = "pluginsEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub plugins_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<IndexMap<String, PluginSource>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<SpeechSettingsPatch>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonToolsConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<MutableDaemonToolGroups>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonToolGroups {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestration: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedules: Option<bool>,
    #[serde(
        rename = "changeRequests",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub change_requests: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderPaseoToolsPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        rename = "disabledTools",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub disabled_tools: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalProfile {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentProfile {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "systemPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub system_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

crate::wire::tagged_union! {
    pub enum PluginSource by "source" {
        Directory(Box<DirectoryPluginSource>) = "directory",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectoryPluginSource {
    pub source: DirectoryPluginSourceSource,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictation: Option<SpeechSettingsPatchDictation>,
    #[serde(rename = "voiceMode", default, skip_serializing_if = "Option::is_none")]
    pub voice_mode: Option<SpeechSettingsPatchVoiceMode>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadProjectConfigRequestMessage {
    pub r#type: ReadProjectConfigRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteProjectConfigRequestMessage {
    pub r#type: WriteProjectConfigRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    pub config: PaseoConfigRaw,
    #[serde(
        rename = "expectedRevision",
        deserialize_with = "crate::wire::required"
    )]
    pub expected_revision: Option<PaseoConfigRevision>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoConfigRaw {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<PaseoWorktreeConfigRaw>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<IndexMap<String, PaseoScriptEntryRaw>>,
    #[serde(
        rename = "metadataGeneration",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub metadata_generation: Option<PaseoConfigRawMetadataGeneration>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeConfigRaw {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<PaseoLifecycleCommandRaw>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardown: Option<PaseoLifecycleCommandRaw>,
    #[serde(
        rename = "teardownTimeoutMs",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub teardown_timeout_ms: Option<Value>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub terminals: Option<Value>,
    #[serde(
        rename = "servicePorts",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub service_ports: Option<PaseoServicePortAllocation>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PaseoLifecycleCommandRaw {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoServicePortAllocation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    #[serde(
        rename = "portScript",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub port_script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoScriptEntryRaw {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub r#type: Option<Value>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub command: Option<Value>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub port: Option<Value>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoConfigRevision {
    #[serde(rename = "mtimeMs")]
    pub mtime_ms: Number,
    pub size: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamStartMessage {
    pub r#type: DictationStreamStartMessageType,
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    pub format: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamChunkMessage {
    pub r#type: DictationStreamChunkMessageType,
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    pub seq: i64,
    pub audio: String,
    pub format: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamFinishMessage {
    pub r#type: DictationStreamFinishMessageType,
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    #[serde(rename = "finalSeq")]
    pub final_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamCancelMessage {
    pub r#type: DictationStreamCancelMessageType,
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAgentRequestMessage {
    pub r#type: CreateAgentRequestMessageType,
    #[serde(
        rename = "idempotencyKey",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub idempotency_key: Option<String>,
    pub config: CreateAgentRequestMessageConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(
        rename = "callerAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub caller_agent_id: Option<String>,
    #[serde(
        rename = "worktreeName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_name: Option<String>,
    #[serde(
        rename = "initialPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub initial_prompt: Option<String>,
    #[serde(
        rename = "clientMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_message_id: Option<String>,
    #[serde(
        rename = "outputSchema",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub output_schema: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<SendAgentMessageRequestImagesItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<CreateAgentRequestMessageGit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<CreateAgentWorktreeTarget>,
    #[serde(
        rename = "autoArchive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_archive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeRequestCheckoutSource {
    pub kind: ChangeRequestCheckoutSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    pub number: i64,
    #[serde(
        rename = "projectPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderModelsRequestMessage {
    pub r#type: ListProviderModelsRequestMessageType,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderModesRequestMessage {
    pub r#type: ListProviderModesRequestMessageType,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderFeaturesRequestMessage {
    pub r#type: ListProviderFeaturesRequestMessageType,
    #[serde(rename = "draftConfig")]
    pub draft_config: ListProviderFeaturesRequestMessageDraftConfig,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderControlsListRequestMessage {
    pub r#type: ProviderControlsListRequestMessageType,
    #[serde(rename = "draftConfig")]
    pub draft_config: ListProviderFeaturesRequestMessageDraftConfig,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListAvailableProvidersRequestMessage {
    pub r#type: ListAvailableProvidersRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetProvidersSnapshotRequestMessage {
    pub r#type: GetProvidersSnapshotRequestMessageType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "ifNoneMatch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub if_none_match: Option<String>,
    #[serde(
        rename = "knownHashes",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub known_hashes: Option<Vec<String>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefreshProvidersSnapshotRequestMessage {
    pub r#type: RefreshProvidersSnapshotRequestMessageType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<String>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderDiagnosticRequestMessage {
    pub r#type: ProviderDiagnosticRequestMessageType,
    pub provider: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationInspectRequestMessage {
    pub r#type: ProviderInstallationInspectRequestMessageType,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationCheckUpdatesRequestMessage {
    pub r#type: ProviderInstallationCheckUpdatesRequestMessageType,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateRequestMessage {
    pub r#type: ProviderInstallationUpdateRequestMessageType,
    pub provider: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateSubscribeRequestMessage {
    pub r#type: ProviderInstallationUpdateSubscribeRequestMessageType,
    pub provider: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageListRequestMessage {
    pub r#type: ProviderUsageListRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageListReportsRequestMessage {
    pub r#type: UsageListReportsRequestMessageType,
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "reportIds", default, skip_serializing_if = "Option::is_none")]
    pub report_ids: Option<Vec<String>>,
    #[serde(
        rename = "forceRefresh",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub force_refresh: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResumeAgentRequestMessage {
    pub r#type: ResumeAgentRequestMessageType,
    #[serde(deserialize_with = "crate::wire::required")]
    pub handle: Option<ResumeAgentRequestMessageHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<ResumeAgentRequestMessageOverrides>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportAgentRequestMessage {
    pub r#type: ImportAgentRequestMessageType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(
        rename = "providerId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_id: Option<String>,
    #[serde(rename = "sessionId", default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(
        rename = "providerHandleId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_handle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(
        rename = "newWorkspace",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub new_workspace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefreshAgentRequestMessage {
    pub r#type: RefreshAgentRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelAgentRequestMessage {
    pub r#type: CancelAgentRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShutdownServerRequestMessage {
    pub r#type: ShutdownServerRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "keepTerminals",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub keep_terminals: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RestartServerRequestMessage {
    pub r#type: RestartServerRequestMessageType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "killTerminals",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub kill_terminals: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonUpdateRequestMessage {
    pub r#type: DaemonUpdateRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentTimelineRequestMessage {
    #[serde(
        rename = "wholeTurns",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub whole_turns: Option<bool>,
    pub r#type: FetchAgentTimelineRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<FetchAgentTimelineRequestMessageDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<AgentTimelineCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<FetchAgentTimelineRequestMessageProjection>,
    #[serde(
        rename = "mergeWindow",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub merge_window: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineCursor {
    pub epoch: String,
    pub seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineSearchRequestMessage {
    pub r#type: AgentTimelineSearchRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineListPromptsRequestMessage {
    pub r#type: AgentTimelineListPromptsRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentListRequestMessage {
    pub r#type: ProviderSubagentListRequestMessageType,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "includeArchived",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_archived: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentsArchiveRequestMessage {
    pub r#type: ProviderSubagentsArchiveRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(
        rename = "subagentIds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subagent_ids: Option<Vec<String>>,
    #[serde(
        rename = "parentSubagentId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub parent_subagent_id: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkListRequestMessage {
    pub r#type: AgentBackgroundWorkListRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkStopRequestMessage {
    pub r#type: AgentBackgroundWorkStopRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "itemId")]
    pub item_id: String,
    #[serde(rename = "stopToken")]
    pub stop_token: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncRequestMessage {
    pub r#type: AgentQueueSyncRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub args: AgentQueueSyncRequestMessageArgs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<SyncSubscribe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<SyncPageRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncSubscribe {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncCursor {
    pub epoch: String,
    #[serde(rename = "afterSeq")]
    pub after_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncPageRequest {
    pub direction: SyncPageRequestDirection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(
        rename = "wholeTurns",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub whole_turns: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncRequestMessage {
    pub r#type: ArchivedWorkspaceHeadSyncRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub args: ArchivedWorkspaceHeadSyncRequestMessageArgs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<SyncSubscribe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<SyncPageRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncRequestMessage {
    pub r#type: ArchivedAgentHeadSyncRequestMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub args: ArchivedAgentHeadSyncRequestMessageArgs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<SyncSubscribe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<SyncPageRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueWithdrawRequestMessage {
    pub r#type: AgentQueueWithdrawRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "messageId")]
    pub message_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueuePromoteRequestMessage {
    pub r#type: AgentQueuePromoteRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "messageId")]
    pub message_id: String,
    #[serde(rename = "activeTurnBehavior")]
    pub active_turn_behavior: ActiveTurnBehavior,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActiveTurnBehavior {
    #[serde(rename = "interrupt")]
    Interrupt,
    #[serde(rename = "steer")]
    Steer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentTimelineRequestMessage {
    pub r#type: ProviderSubagentTimelineRequestMessageType,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(rename = "subagentId")]
    pub subagent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<ProviderSubagentTimelineRequestMessageDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<AgentTimelineCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentTimelineSubscriptionRequestMessage {
    pub r#type: SetAgentTimelineSubscriptionRequestMessageType,
    #[serde(rename = "agentIds")]
    pub agent_ids: Vec<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursors: Option<IndexMap<String, AgentTimelineCursor>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentForkContextRequestMessage {
    pub r#type: AgentForkContextRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(
        rename = "boundaryCursor",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_cursor: Option<AgentTimelineCursor>,
    #[serde(
        rename = "boundaryMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_message_id: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModeRequestMessage {
    pub r#type: SetAgentModeRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "modeId")]
    pub mode_id: String,
    #[serde(
        rename = "expectedProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_provider: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModelRequestMessage {
    pub r#type: SetAgentModelRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "modelId", deserialize_with = "crate::wire::required")]
    pub model_id: Option<String>,
    #[serde(
        rename = "expectedProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_provider: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentThinkingRequestMessage {
    pub r#type: SetAgentThinkingRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(
        rename = "thinkingOptionId",
        deserialize_with = "crate::wire::required"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "expectedProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_provider: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentFeatureRequestMessage {
    pub r#type: SetAgentFeatureRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "featureId")]
    pub feature_id: String,
    pub value: Value,
    #[serde(
        rename = "expectedProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_provider: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentConfigApplyRequestMessage {
    pub r#type: AgentConfigApplyRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub config: AgentConfigApply,
    #[serde(
        rename = "expectedProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_provider: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentConfigApply {
    #[serde(
        rename = "modelId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model_id: Option<Option<String>>,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentDetachRequestMessage {
    pub r#type: AgentDetachRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRewindRequestMessage {
    pub r#type: AgentRewindRequestMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "messageId")]
    pub message_id: String,
    pub mode: AgentRewindMode,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentRewindMode {
    #[serde(rename = "conversation")]
    Conversation,
    #[serde(rename = "files")]
    Files,
    #[serde(rename = "both")]
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionResponseMessage {
    pub r#type: AgentPermissionResponseMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub response: AgentPermissionResponse,
}

crate::wire::tagged_union! {
    pub enum AgentPermissionResponse by "behavior" {
        Allow(Box<AgentPermissionResponseAllow>) = "allow",
        Deny(Box<AgentPermissionResponseDeny>) = "deny",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffSubscribeRequest {
    pub r#type: DiffSubscribeRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub cwd: String,
    pub base: DiffEndpoint,
    pub head: DiffEndpoint,
    #[serde(rename = "mergeBase", default, skip_serializing_if = "Option::is_none")]
    pub merge_base: Option<bool>,
    #[serde(
        rename = "ignoreWhitespace",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub ignore_whitespace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<bool>,
}

crate::wire::tagged_union! {
    pub enum DiffEndpoint by "kind" {
        Rev(Box<DiffEndpointRev>) = "rev",
        Index(Box<DiffEndpointIndex>) = "index",
        Worktree(Box<DiffEndpointWorktree>) = "worktree",
        Empty(Box<DiffEndpointEmpty>) = "empty",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffUnsubscribeRequest {
    pub r#type: DiffUnsubscribeRequestType,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusRequest {
    pub r#type: CheckoutStatusRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetRequest {
    pub r#type: CheckoutDiffGetRequestType,
    pub cwd: String,
    pub compare: CheckoutDiffGetRequestCompare,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeCheckoutDiffRequest {
    pub r#type: SubscribeCheckoutDiffRequestType,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub cwd: String,
    pub compare: CheckoutDiffGetRequestCompare,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsubscribeCheckoutDiffRequest {
    pub r#type: UnsubscribeCheckoutDiffRequestType,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitRequest {
    pub r#type: CheckoutCommitRequestType,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(rename = "addAll", default, skip_serializing_if = "Option::is_none")]
    pub add_all: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutMergeRequest {
    pub r#type: CheckoutMergeRequestType,
    pub cwd: String,
    #[serde(rename = "baseRef", default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<CheckoutMergeRequestStrategy>,
    #[serde(
        rename = "requireCleanTarget",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub require_clean_target: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutMergeFromBaseRequest {
    pub r#type: CheckoutMergeFromBaseRequestType,
    pub cwd: String,
    #[serde(rename = "baseRef", default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    #[serde(
        rename = "requireCleanTarget",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub require_clean_target: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPullRequest {
    pub r#type: CheckoutPullRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPushRequest {
    pub r#type: CheckoutPushRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRefreshRequest {
    pub r#type: CheckoutRefreshRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiscardChangesRequest {
    pub r#type: CheckoutDiscardChangesRequestType,
    pub cwd: String,
    pub paths: Vec<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrCreateRequest {
    pub r#type: CheckoutPrCreateRequestType,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(rename = "baseRef", default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrMergeRequest {
    pub r#type: CheckoutPrMergeRequestType,
    pub cwd: String,
    #[serde(rename = "mergeMethod")]
    pub merge_method: CheckoutPrMergeRequestMergeMethod,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutForgeSetAutoMergeRequest {
    pub r#type: CheckoutForgeSetAutoMergeRequestType,
    pub cwd: String,
    pub enabled: bool,
    #[serde(
        rename = "mergeMethod",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub merge_method: Option<CheckoutForgeSetAutoMergeRequestMergeMethod>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutGithubSetAutoMergeRequest {
    pub r#type: CheckoutGithubSetAutoMergeRequestType,
    pub cwd: String,
    pub enabled: bool,
    #[serde(
        rename = "mergeMethod",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub merge_method: Option<CheckoutGithubSetAutoMergeRequestMergeMethod>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitsListRequest {
    pub r#type: CheckoutCommitsListRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutWorktreesListRequest {
    pub r#type: CheckoutWorktreesListRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitFileDiffRequest {
    pub r#type: CheckoutCommitFileDiffRequestType,
    pub cwd: String,
    pub sha: String,
    pub path: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutForgeGetCheckDetailsRequest {
    pub cwd: String,
    #[serde(rename = "repoOwner", default, skip_serializing_if = "Option::is_none")]
    pub repo_owner: Option<String>,
    #[serde(rename = "repoName", default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    #[serde(
        rename = "checkRunId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub check_run_id: Option<i64>,
    #[serde(
        rename = "workflowRunId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workflow_run_id: Option<i64>,
    #[serde(
        rename = "changeRequestNumber",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub change_request_number: Option<i64>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub r#type: CheckoutForgeGetCheckDetailsRequestType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutGithubGetCheckDetailsRequest {
    pub cwd: String,
    #[serde(rename = "repoOwner", default, skip_serializing_if = "Option::is_none")]
    pub repo_owner: Option<String>,
    #[serde(rename = "repoName", default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    #[serde(
        rename = "checkRunId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub check_run_id: Option<i64>,
    #[serde(
        rename = "workflowRunId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workflow_run_id: Option<i64>,
    #[serde(
        rename = "changeRequestNumber",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub change_request_number: Option<i64>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub r#type: CheckoutGithubGetCheckDetailsRequestType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusRequest {
    pub r#type: CheckoutPrStatusRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineRequest {
    pub r#type: PullRequestTimelineRequestType,
    pub cwd: String,
    #[serde(rename = "prNumber")]
    pub pr_number: Number,
    #[serde(rename = "repoOwner")]
    pub repo_owner: String,
    #[serde(rename = "repoName")]
    pub repo_name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutSwitchBranchRequest {
    pub r#type: CheckoutSwitchBranchRequestType,
    pub cwd: String,
    pub branch: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRenameBranchRequest {
    pub r#type: CheckoutRenameBranchRequestType,
    pub cwd: String,
    pub branch: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashSaveRequest {
    pub r#type: StashSaveRequestType,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashPopRequest {
    pub r#type: StashPopRequestType,
    pub cwd: String,
    #[serde(rename = "stashIndex")]
    pub stash_index: i64,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashListRequest {
    pub r#type: StashListRequestType,
    pub cwd: String,
    #[serde(rename = "paseoOnly", default, skip_serializing_if = "Option::is_none")]
    pub paseo_only: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidateBranchRequest {
    pub r#type: ValidateBranchRequestType,
    pub cwd: String,
    #[serde(rename = "branchName")]
    pub branch_name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchSuggestionsRequest {
    pub r#type: BranchSuggestionsRequestType,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(rename = "refMode", default, skip_serializing_if = "Option::is_none")]
    pub ref_mode: Option<BranchSuggestionsRequestRefMode>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeSearchRequest {
    pub r#type: ForgeSearchRequestType,
    pub cwd: String,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<ForgeSearchKind>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForgeSearchKind {
    #[serde(rename = "issue")]
    Issue,
    #[serde(rename = "change_request")]
    ChangeRequest,
    #[serde(rename = "github-issue")]
    GithubIssue,
    #[serde(rename = "github-pr")]
    GithubPr,
    #[serde(rename = "pr")]
    Pr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitHubSearchRequest {
    pub r#type: GitHubSearchRequestType,
    pub cwd: String,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<ForgeSearchKind>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectorySuggestionsRequest {
    pub r#type: DirectorySuggestionsRequestType,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "includeFiles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_files: Option<bool>,
    #[serde(
        rename = "includeDirectories",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_directories: Option<bool>,
    #[serde(rename = "matchMode", default, skip_serializing_if = "Option::is_none")]
    pub match_mode: Option<DirectorySuggestionsRequestMatchMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeListRequest {
    pub r#type: PaseoWorktreeListRequestType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "repoRoot", default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeArchiveRequest {
    pub r#type: PaseoWorktreeArchiveRequestType,
    #[serde(
        rename = "worktreePath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_path: Option<String>,
    #[serde(rename = "repoRoot", default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    #[serde(
        rename = "branchName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub branch_name: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    /// Paseo reads a missing value as `"workspace"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<PaseoWorktreeArchiveRequestScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "deleteWorktreeFromDisk",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub delete_worktree_from_disk: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreatePaseoWorktreeRequest {
    pub r#type: CreatePaseoWorktreeRequestType,
    pub cwd: String,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(
        rename = "worktreeSlug",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_slug: Option<String>,
    #[serde(
        rename = "nameContext",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub name_context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
    #[serde(
        rename = "firstAgentContext",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub first_agent_context: Option<FirstAgentContext>,
    #[serde(rename = "refName", default, skip_serializing_if = "Option::is_none")]
    pub ref_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<CreatePaseoWorktreeRequestAction>,
    #[serde(
        rename = "checkoutSource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub checkout_source: Option<ChangeRequestCheckoutSource>,
    #[serde(
        rename = "githubPrNumber",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub github_pr_number: Option<i64>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FirstAgentContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupStatusRequest {
    pub r#type: WorkspaceSetupStatusRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSubscribeRequest {
    pub r#type: WorkspaceSetupSubscribeRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupRunRequest {
    pub r#type: WorkspaceSetupRunRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyListAvailableEditorsRequest {
    pub r#type: LegacyListAvailableEditorsRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyOpenInEditorRequest {
    pub r#type: LegacyOpenInEditorRequestType,
    pub path: String,
    #[serde(rename = "editorId")]
    pub editor_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<LegacyOpenInEditorRequestMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenProjectRequest {
    pub r#type: OpenProjectRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectAddRequest {
    pub r#type: ProjectAddRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCreateDirectoryRequest {
    pub r#type: ProjectCreateDirectoryRequestType,
    #[serde(rename = "parentPath")]
    pub parent_path: String,
    pub name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceGithubSearchRepositoriesRequest {
    pub r#type: WorkspaceGithubSearchRepositoriesRequestType,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectGithubCloneRequest {
    pub r#type: ProjectGithubCloneRequestType,
    pub repo: String,
    #[serde(
        rename = "cloneProtocol",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub clone_protocol: Option<ProjectGithubCloneProtocol>,
    #[serde(rename = "targetDirectory")]
    pub target_directory: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectGithubCloneProtocol {
    #[serde(rename = "https")]
    Https,
    #[serde(rename = "ssh")]
    Ssh,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveWorkspaceRequest {
    pub r#type: ArchiveWorkspaceRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreateRequest {
    pub r#type: WorkspaceCreateRequestType,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<WorkspaceInitialAgent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "idempotencyKey",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "firstAgentContext",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub first_agent_context: Option<FirstAgentContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    #[serde(
        rename = "callerAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub caller_agent_id: Option<String>,
    pub source: WorkspaceCreateRequestSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceInitialAgent {
    pub config: CreateAgentRequestMessageConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
    #[serde(
        rename = "callerAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub caller_agent_id: Option<String>,
    #[serde(
        rename = "initialPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub initial_prompt: Option<String>,
    #[serde(
        rename = "clientMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_message_id: Option<String>,
    #[serde(
        rename = "outputSchema",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub output_schema: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<SendAgentMessageRequestImagesItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
    #[serde(
        rename = "autoArchive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_archive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentCreateRequest {
    pub r#type: AgentCreateRequestType,
    #[serde(
        rename = "idempotencyKey",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub idempotency_key: Option<String>,
    pub config: CreateAgentRequestMessageConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(
        rename = "callerAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub caller_agent_id: Option<String>,
    #[serde(
        rename = "worktreeName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_name: Option<String>,
    #[serde(
        rename = "initialPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub initial_prompt: Option<String>,
    #[serde(
        rename = "clientMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_message_id: Option<String>,
    #[serde(
        rename = "outputSchema",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub output_schema: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<SendAgentMessageRequestImagesItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<CreateAgentRequestMessageGit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<CreateAgentWorktreeTarget>,
    #[serde(
        rename = "autoArchive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_archive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSubscribeRequest {
    pub r#type: CreationSubscribeRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub kind: CreationSubscribeRequestKind,
    #[serde(rename = "idempotencyKey")]
    pub idempotency_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceClearAttentionRequest {
    pub r#type: WorkspaceClearAttentionRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: WorkspaceClearAttentionRequestWorkspaceId,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMarkUnreadRequest {
    pub r#type: WorkspaceMarkUnreadRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileExplorerRequest {
    pub r#type: FileExplorerRequestType,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub mode: FileExplorerRequestMode,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "acceptBinary",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub accept_binary: Option<bool>,
    #[serde(rename = "maxBytes", default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    #[serde(
        rename = "ifRevision",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub if_revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileSubscribeRequest {
    pub r#type: FileSubscribeRequestType,
    pub cwd: String,
    pub path: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUnsubscribeRequest {
    pub r#type: FileUnsubscribeRequestType,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileWriteRequest {
    pub r#type: FileWriteRequestType,
    pub cwd: String,
    pub path: String,
    pub content: String,
    #[serde(
        rename = "contentEncoding",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub content_encoding: Option<FileWriteRequestContentEncoding>,
    #[serde(rename = "expectedModifiedAt")]
    pub expected_modified_at: String,
    #[serde(
        rename = "expectedRevision",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_revision: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryCreateRequest {
    pub r#type: FileEntryCreateRequestType,
    pub cwd: String,
    #[serde(rename = "parentPath")]
    pub parent_path: String,
    pub name: String,
    pub kind: FileEntryCreateRequestKind,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryRenameRequest {
    pub r#type: FileEntryRenameRequestType,
    pub cwd: String,
    pub path: String,
    pub name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryDuplicateRequest {
    pub r#type: FileEntryDuplicateRequestType,
    pub cwd: String,
    pub path: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryDeleteRequest {
    pub r#type: FileEntryDeleteRequestType,
    pub cwd: String,
    pub path: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconRequest {
    pub r#type: ProjectIconRequestType,
    pub cwd: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconGetRequest {
    pub r#type: ProjectIconGetRequestType,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDownloadTokenRequest {
    pub r#type: FileDownloadTokenRequestType,
    pub cwd: String,
    pub path: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUploadRequest {
    pub r#type: FileUploadRequestType,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub size: i64,
    #[serde(rename = "modifiedAt")]
    pub modified_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClearAgentAttentionMessage {
    pub r#type: ClearAgentAttentionMessageType,
    #[serde(rename = "agentId")]
    pub agent_id: ClearAgentAttentionMessageAgentId,
    #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientHeartbeatMessage {
    pub r#type: ClientHeartbeatMessageType,
    #[serde(rename = "deviceType")]
    pub device_type: ClientHeartbeatMessageDeviceType,
    #[serde(rename = "focusedAgentId", deserialize_with = "crate::wire::required")]
    pub focused_agent_id: Option<String>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "focusedTerminalId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub focused_terminal_id: Option<Option<String>>,
    #[serde(rename = "lastActivityAt")]
    pub last_activity_at: String,
    #[serde(rename = "appVisible")]
    pub app_visible: bool,
    #[serde(
        rename = "appVisibilityChangedAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub app_visibility_changed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PingMessage {
    pub r#type: PingMessageType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "clientSentAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_sent_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListCommandsRequest {
    pub r#type: ListCommandsRequestType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(
        rename = "draftConfig",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub draft_config: Option<ListProviderFeaturesRequestMessageDraftConfig>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegisterPushTokenMessage {
    pub r#type: RegisterPushTokenMessageType,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferences: Option<NotificationPreferences>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationPreferences {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        rename = "hidePreviews",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub hide_previews: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<NotificationEventsPreferences>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<NotificationPluginsPreferences>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationEventsPreferences {
    #[serde(
        rename = "agentPermission",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_permission: Option<bool>,
    #[serde(
        rename = "agentError",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_error: Option<bool>,
    #[serde(
        rename = "agentFinished",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_finished: Option<bool>,
    #[serde(
        rename = "terminalNeedsInput",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminal_needs_input: Option<bool>,
    #[serde(
        rename = "terminalFinished",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminal_finished: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationPluginsPreferences {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushUnregisterRequest {
    pub r#type: PushUnregisterRequestType,
    pub token: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListTerminalsRequest {
    pub r#type: ListTerminalsRequestType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalsRequest {
    pub r#type: SubscribeTerminalsRequestType,
    #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsubscribeTerminalsRequest {
    pub r#type: UnsubscribeTerminalsRequestType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTerminalRequest {
    pub r#type: CreateTerminalRequestType,
    pub cwd: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(
        rename = "defaultColors",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_colors: Option<TerminalDefaultColors>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<CreateTerminalRequestSize>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalDefaultColors {
    pub foreground: String,
    pub background: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenameTerminalRequest {
    pub r#type: RenameTerminalRequestType,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub title: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartWorkspaceScriptRequest {
    pub r#type: StartWorkspaceScriptRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "scriptName")]
    pub script_name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptListRequest {
    pub r#type: WorkspaceScriptListRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptStartRequest {
    pub r#type: WorkspaceScriptStartRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "scriptName")]
    pub script_name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptStopRequest {
    pub r#type: WorkspaceScriptStopRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "scriptName")]
    pub script_name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptTunnelOpenRequest {
    pub r#type: WorkspaceScriptTunnelOpenRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "scriptName")]
    pub script_name: String,
    #[serde(rename = "providerId")]
    pub provider_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptTunnelCloseRequest {
    pub r#type: WorkspaceScriptTunnelCloseRequestType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "scriptName")]
    pub script_name: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalRequest {
    pub r#type: SubscribeTerminalRequestType,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<SubscribeTerminalRequestRestore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsubscribeTerminalRequest {
    pub r#type: UnsubscribeTerminalRequestType,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalInput {
    pub r#type: TerminalInputType,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub message: TerminalInputMessage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KillTerminalRequest {
    pub r#type: KillTerminalRequestType,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureTerminalRequest {
    pub r#type: CaptureTerminalRequestType,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
    /// Paseo reads a missing value as `true`.
    #[serde(rename = "stripAnsi", default, skip_serializing_if = "Option::is_none")]
    pub strip_ansi: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatCreateRequest {
    pub r#type: ChatCreateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatListRequest {
    pub r#type: ChatListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatInspectRequest {
    pub r#type: ChatInspectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub room: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatDeleteRequest {
    pub r#type: ChatDeleteRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub room: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatPostRequest {
    pub r#type: ChatPostRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub room: String,
    pub body: String,
    #[serde(
        rename = "authorAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub author_agent_id: Option<String>,
    #[serde(
        rename = "replyToMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub reply_to_message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatReadRequest {
    pub r#type: ChatReadRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub room: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(
        rename = "authorAgentId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub author_agent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatWaitRequest {
    pub r#type: ChatWaitRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub room: String,
    #[serde(
        rename = "afterMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub after_message_id: Option<String>,
    #[serde(rename = "timeoutMs", default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCreateRequest {
    pub r#type: ScheduleCreateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub cadence: ScheduleCadence,
    pub target: ScheduleCreateRequestTarget,
    #[serde(rename = "maxRuns", default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<i64>,
    #[serde(rename = "expiresAt", default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(
        rename = "runOnCreate",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub run_on_create: Option<bool>,
}

crate::wire::tagged_union! {
    pub enum ScheduleCadence by "type" {
        Every(Box<ScheduleCadenceEvery>) = "every",
        Cron(Box<ScheduleCadenceCron>) = "cron",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleListRequest {
    pub r#type: ScheduleListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsListRequest {
    pub r#type: SpeechLocalModelsListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsDownloadRequest {
    pub r#type: SpeechLocalModelsDownloadRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "modelId")]
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsDeleteRequest {
    pub r#type: SpeechLocalModelsDeleteRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "modelId")]
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleInspectRequest {
    pub r#type: ScheduleInspectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleLogsRequest {
    pub r#type: ScheduleLogsRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchedulePauseRequest {
    pub r#type: SchedulePauseRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleResumeRequest {
    pub r#type: ScheduleResumeRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleDeleteRequest {
    pub r#type: ScheduleDeleteRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRunOnceRequest {
    pub r#type: ScheduleRunOnceRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleUpdateRequest {
    pub r#type: ScheduleUpdateRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub name: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cadence: Option<ScheduleCadence>,
    #[serde(
        rename = "newAgentConfig",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub new_agent_config: Option<ScheduleUpdateRequestNewAgentConfig>,
    #[serde(
        rename = "maxRuns",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub max_runs: Option<Option<i64>>,
    #[serde(
        rename = "expiresAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub expires_at: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopRunRequest {
    pub r#type: LoopRunRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub prompt: String,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(
        rename = "workerProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worker_provider: Option<String>,
    #[serde(
        rename = "workerModel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worker_model: Option<String>,
    #[serde(
        rename = "verifierProvider",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub verifier_provider: Option<String>,
    #[serde(
        rename = "verifierModel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub verifier_model: Option<String>,
    #[serde(
        rename = "verifierModeId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub verifier_mode_id: Option<String>,
    #[serde(
        rename = "verifyPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub verify_prompt: Option<String>,
    #[serde(
        rename = "verifyChecks",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub verify_checks: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "sleepMs", default, skip_serializing_if = "Option::is_none")]
    pub sleep_ms: Option<i64>,
    #[serde(
        rename = "maxIterations",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub max_iterations: Option<i64>,
    #[serde(rename = "maxTimeMs", default, skip_serializing_if = "Option::is_none")]
    pub max_time_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopListRequest {
    pub r#type: LoopListRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopInspectRequest {
    pub r#type: LoopInspectRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopLogsRequest {
    pub r#type: LoopLogsRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub id: String,
    #[serde(rename = "afterSeq", default, skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopStopRequest {
    pub r#type: LoopStopRequestType,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub id: String,
}

crate::wire::tagged_union! {
    pub enum DaemonFrame by "type" {
        Pong(Box<WSPongMessage>) = "pong",
        Session(Box<WSSessionOutbound>) = "session",
        HelloRejected(Box<WSHelloRejectedMessage>) = "hello.rejected",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSPongMessage {
    pub r#type: WSPongMessageType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSSessionOutbound {
    pub r#type: WSSessionOutboundType,
    pub message: SessionOutboundMessage,
}

crate::wire::tagged_union! {
    pub enum SessionOutboundMessage by "type" {
        DaemonClientsListResponse(Box<DaemonClientsListResponse>) = "daemon.clients.list.response",
        DaemonClientsChanged(Box<DaemonClientsChanged>) = "daemon.clients.changed",
        HostsListResponse(Box<HostsListResponse>) = "hosts.list.response",
        HostsChanged(Box<HostsChanged>) = "hosts.changed",
        HostsAddResponse(Box<HostsAddResponse>) = "hosts.add.response",
        HostsUpdateResponse(Box<HostsUpdateResponse>) = "hosts.update.response",
        HostsRemoveResponse(Box<HostsRemoveResponse>) = "hosts.remove.response",
        HostsLinkOpenResponse(Box<HostsLinkOpenResponse>) = "hosts.link.open.response",
        HostsRouteOpenResponse(Box<HostsRouteOpenResponse>) = "hosts.route.open.response",
        HostsRouteFrame(Box<HostsRouteFrame>) = "hosts.route.frame",
        HostsRouteClosed(Box<HostsRouteClosed>) = "hosts.route.closed",
        TunnelProvidersListResponse(Box<TunnelProvidersListResponse>) = "tunnel.providers.list.response",
        TunnelExposuresListResponse(Box<TunnelExposuresListResponse>) = "tunnel.exposures.list.response",
        TunnelExposureChanged(Box<TunnelExposureChanged>) = "tunnel.exposure.changed",
        TunnelExposureOpenResponse(Box<TunnelExposureOpenResponse>) = "tunnel.exposure.open.response",
        TunnelExposureCloseResponse(Box<TunnelExposureCloseResponse>) = "tunnel.exposure.close.response",
        McpServerGetStatusResponse(Box<McpServerGetStatusResponse>) = "mcp_server.get_status.response",
        McpServerStatusChanged(Box<McpServerStatusChanged>) = "mcp_server.status.changed",
        McpServerConfigureResponse(Box<McpServerConfigureResponse>) = "mcp_server.configure.response",
        McpServerAccessListResponse(Box<McpServerAccessListResponse>) = "mcp_server.access.list.response",
        McpServerAccessChanged(Box<McpServerAccessChanged>) = "mcp_server.access.changed",
        McpServerTokensCreateResponse(Box<McpServerTokensCreateResponse>) = "mcp_server.tokens.create.response",
        McpServerCredentialsRevokeResponse(Box<McpServerCredentialsRevokeResponse>) = "mcp_server.credentials.revoke.response",
        McpServerApprovalsDecideResponse(Box<McpServerApprovalsDecideResponse>) = "mcp_server.approvals.decide.response",
        McpServerApprovalCodesCreateResponse(Box<McpServerApprovalCodesCreateResponse>) = "mcp_server.approval_codes.create.response",
        NetworkTunnelCreateTicketResponse(Box<NetworkTunnelCreateTicketResponse>) = "network.tunnel.create_ticket.response",
        BrowserHostRegisterResponse(Box<BrowserHostRegisterResponse>) = "browser.host.register.response",
        SubscriptionReleaseResponse(Box<SubscriptionReleaseResponse>) = "subscription.release.response",
        SessionEventsSetSubscriptionResponse(Box<SessionEventsSetSubscriptionResponse>) = "session.events.set_subscription.response",
        HubExecutionAgentCreateResponse(Box<HubExecutionAgentCreateResponse>) = "hub.execution.agent.create.response",
        HubExecutionAgentValidateResponse(Box<HubExecutionAgentValidateResponse>) = "hub.execution.agent.validate.response",
        HubExecutionControlResponse(Box<HubExecutionControlResponse>) = "hub.execution.control.response",
        HubExecutionAgentUpdate(Box<HubExecutionAgentUpdate>) = "hub.execution.agent.update",
        HubExecutionAgentStream(Box<HubExecutionAgentStream>) = "hub.execution.agent.stream",
        BrowserAutomationExecuteRequest(Box<BrowserAutomationExecuteRequest>) = "browser.automation.execute.request",
        PluginCatalogGetResponse(Box<PluginCatalogGetResponse>) = "plugin.catalog.get.response",
        PluginListResponse(Box<PluginListResponse>) = "plugin.list.response",
        PluginLogsGetResponse(Box<PluginLogsGetResponse>) = "plugin.logs.get.response",
        PluginDirectoryInstallResponse(Box<PluginDirectoryInstallResponse>) = "plugin.directory.install.response",
        PluginDirectoryInspectResponse(Box<PluginDirectoryInspectResponse>) = "plugin.directory.inspect.response",
        PluginSourceInstallResponse(Box<PluginSourceInstallResponse>) = "plugin.source.install.response",
        PluginSourceStatusResponse(Box<PluginSourceStatusResponse>) = "plugin.source.status.response",
        PluginRegistryListResponse(Box<PluginRegistryListResponse>) = "plugin.registry.list.response",
        PluginRegistryGetResponse(Box<PluginRegistryGetResponse>) = "plugin.registry.get.response",
        PluginSourceUpdateResponse(Box<PluginSourceUpdateResponse>) = "plugin.source.update.response",
        PluginSourceUpdatePreviewResponse(Box<PluginUpdatePreviewResponse>) = "plugin.source.update.preview.response",
        PluginSourceUpdateApplyResponse(Box<PluginUpdateApplyResponse>) = "plugin.source.update.apply.response",
        PluginReloadResponse(Box<PluginReloadResponse>) = "plugin.reload.response",
        PluginEnableResponse(Box<PluginEnableResponse>) = "plugin.enable.response",
        PluginDisableResponse(Box<PluginDisableResponse>) = "plugin.disable.response",
        PluginSetRequiredResponse(Box<PluginSetRequiredResponse>) = "plugin.set_required.response",
        PluginRemoveResponse(Box<PluginRemoveResponse>) = "plugin.remove.response",
        PluginRpcInvokeResponse(Box<PluginRpcInvokeResponse>) = "plugin.rpc.invoke.response",
        PluginRpcSubscribeResponse(Box<PluginRpcSubscribeResponse>) = "plugin.rpc.subscribe.response",
        PluginRpcEvent(Box<PluginRpcEvent>) = "plugin.rpc.event",
        PluginRpcClosed(Box<PluginRpcClosed>) = "plugin.rpc.closed",
        AgentTimelineAppendResponse(Box<AgentTimelineAppendResponse>) = "agent.timeline.append.response",
        AgentSkillsGetStatusResponse(Box<AgentSkillsGetStatusResponse>) = "agent.skills.get_status.response",
        AgentSkillsReconcileResponse(Box<AgentSkillsReconcileResponse>) = "agent.skills.reconcile.response",
        AgentSkillsUninstallResponse(Box<AgentSkillsUninstallResponse>) = "agent.skills.uninstall.response",
        AgentSkillsSaveSelectionResponse(Box<AgentSkillsSaveSelectionResponse>) = "agent.skills.save_selection.response",
        AgentSkillsImportLegacySelectionResponse(Box<AgentSkillsImportLegacySelectionResponse>) = "agent.skills.import_legacy_selection.response",
        ActivityLog(Box<ActivityLogMessage>) = "activity_log",
        AssistantChunk(Box<AssistantChunkMessage>) = "assistant_chunk",
        AudioOutput(Box<AudioOutputMessage>) = "audio_output",
        TranscriptionResult(Box<TranscriptionResultMessage>) = "transcription_result",
        VoiceInputState(Box<VoiceInputStateMessage>) = "voice_input_state",
        DictationStreamAck(Box<DictationStreamAckMessage>) = "dictation_stream_ack",
        DictationStreamFinishAccepted(Box<DictationStreamFinishAcceptedMessage>) = "dictation_stream_finish_accepted",
        DictationStreamPartial(Box<DictationStreamPartialMessage>) = "dictation_stream_partial",
        DictationStreamFinal(Box<DictationStreamFinalMessage>) = "dictation_stream_final",
        DictationStreamError(Box<DictationStreamErrorMessage>) = "dictation_stream_error",
        Status(Box<StatusMessage>) = "status",
        Pong(Box<PongMessage>) = "pong",
        PushUnregisterResponse(Box<PushUnregisterResponse>) = "push.unregister.response",
        RpcError(Box<RpcErrorMessage>) = "rpc_error",
        Artifact(Box<ArtifactMessage>) = "artifact",
        AgentUpdate(Box<AgentUpdateMessage>) = "agent_update",
        WorkspaceUpdate(Box<WorkspaceUpdateMessage>) = "workspace_update",
        WorkspaceLabelListResponse(Box<WorkspaceLabelListResponse>) = "workspace.label.list.response",
        WorkspaceLabelUpdate(Box<WorkspaceLabelUpdate>) = "workspace.label.update",
        WorkspaceLabelAssignmentSetResponse(Box<WorkspaceLabelAssignmentSetResponse>) = "workspace.label.assignment.set.response",
        WorkspaceLabelUpdateResponse(Box<WorkspaceLabelUpdateResponse>) = "workspace.label.update.response",
        WorkspaceLabelDeleteResponse(Box<WorkspaceLabelDeleteResponse>) = "workspace.label.delete.response",
        WorkspaceLabelDeleteInspectResponse(Box<WorkspaceLabelDeleteInspectResponse>) = "workspace.label.delete.inspect.response",
        ProjectUpdate(Box<ProjectUpdateMessage>) = "project.update",
        ProjectListResponse(Box<ProjectListResponseMessage>) = "project.list.response",
        ProjectSuggestionsResponse(Box<ProjectSuggestionsResponse>) = "project.suggestions.response",
        ScriptStatusUpdate(Box<ScriptStatusUpdateMessage>) = "script_status_update",
        WorkspaceSetupProgress(Box<WorkspaceSetupProgressMessage>) = "workspace_setup_progress",
        WorkspaceSetupStatusResponse(Box<WorkspaceSetupStatusResponseMessage>) = "workspace_setup_status_response",
        WorkspaceSetupSubscribeResponse(Box<WorkspaceSetupSubscribeResponse>) = "workspace.setup.subscribe.response",
        WorkspaceSetupRunResponse(Box<WorkspaceSetupRunResponseMessage>) = "workspace.setup.run.response",
        AgentStream(Box<AgentStreamMessage>) = "agent_stream",
        AgentStatus(Box<AgentStatusMessage>) = "agent_status",
        FetchAgentsResponse(Box<FetchAgentsResponseMessage>) = "fetch_agents_response",
        FetchAgentHistoryResponse(Box<FetchAgentHistoryResponseMessage>) = "fetch_agent_history_response",
        FetchRecentProviderSessionsResponse(Box<FetchRecentProviderSessionsResponseMessage>) = "fetch_recent_provider_sessions_response",
        FetchWorkspacesResponse(Box<FetchWorkspacesResponseMessage>) = "fetch_workspaces_response",
        FetchWorkspaceResponse(Box<FetchWorkspaceResponseMessage>) = "fetch_workspace_response",
        ProjectAddResponse(Box<ProjectAddResponse>) = "project.add.response",
        ProjectCreateDirectoryResponse(Box<ProjectCreateDirectoryResponse>) = "project.create_directory.response",
        OpenProjectResponse(Box<OpenProjectResponseMessage>) = "open_project_response",
        WorkspaceGithubSearchRepositoriesResponse(Box<WorkspaceGithubSearchRepositoriesResponse>) = "workspace.github.search_repositories.response",
        ProjectGithubCloneResponse(Box<ProjectGithubCloneResponse>) = "project.github.clone.response",
        StartWorkspaceScriptResponse(Box<StartWorkspaceScriptResponseMessage>) = "start_workspace_script_response",
        WorkspaceScriptListResponse(Box<WorkspaceScriptListResponseMessage>) = "workspace.script.list.response",
        WorkspaceScriptStartResponse(Box<WorkspaceScriptStartResponseMessage>) = "workspace.script.start.response",
        WorkspaceScriptStopResponse(Box<WorkspaceScriptStopResponseMessage>) = "workspace.script.stop.response",
        WorkspaceScriptTunnelOpenResponse(Box<WorkspaceScriptTunnelOpenResponseMessage>) = "workspace.script.tunnel.open.response",
        WorkspaceScriptTunnelCloseResponse(Box<WorkspaceScriptTunnelCloseResponseMessage>) = "workspace.script.tunnel.close.response",
        ListAvailableEditorsResponse(Box<LegacyListAvailableEditorsResponseMessage>) = "list_available_editors_response",
        OpenInEditorResponse(Box<LegacyOpenInEditorResponseMessage>) = "open_in_editor_response",
        ArchiveWorkspaceResponse(Box<ArchiveWorkspaceResponseMessage>) = "archive_workspace_response",
        FetchAgentResponse(Box<FetchAgentResponseMessage>) = "fetch_agent_response",
        FetchAgentTimelineResponse(Box<FetchAgentTimelineResponseMessage>) = "fetch_agent_timeline_response",
        AgentTimelineReplacement(Box<AgentTimelineReplacementMessage>) = "agent.timeline.replacement",
        AgentTimelineRewind(Box<AgentTimelineRewindMessage>) = "agent.timeline.rewind",
        AgentTimelineSearchResponse(Box<AgentTimelineSearchResponseMessage>) = "agent.timeline.search.response",
        AgentTimelineListPromptsResponse(Box<AgentTimelineListPromptsResponseMessage>) = "agent.timeline.list_prompts.response",
        AgentProviderSubagentsListResponse(Box<ProviderSubagentListResponseMessage>) = "agent.provider_subagents.list.response",
        AgentProviderSubagentsArchiveResponse(Box<ProviderSubagentsArchiveResponseMessage>) = "agent.provider_subagents.archive.response",
        AgentProviderSubagentsTimelineGetResponse(Box<ProviderSubagentTimelineResponseMessage>) = "agent.provider_subagents.timeline.get.response",
        AgentProviderSubagentsUpdate(Box<ProviderSubagentUpdateMessage>) = "agent.provider_subagents.update",
        AgentBackgroundWorkListResponse(Box<AgentBackgroundWorkListResponseMessage>) = "agent.background_work.list.response",
        AgentBackgroundWorkStopResponse(Box<AgentBackgroundWorkStopResponseMessage>) = "agent.background_work.stop.response",
        AgentBackgroundWorkUpdate(Box<AgentBackgroundWorkUpdateMessage>) = "agent.background_work.update",
        AgentQueueSyncResponse(Box<AgentQueueSyncResponseMessage>) = "agent.queue.sync.response",
        AgentQueueWithdrawResponse(Box<AgentQueueWithdrawResponseMessage>) = "agent.queue.withdraw.response",
        AgentQueuePromoteResponse(Box<AgentQueuePromoteResponseMessage>) = "agent.queue.promote.response",
        AgentQueueUpdate(Box<AgentQueueUpdateMessage>) = "agent.queue.update",
        WorkspaceArchiveSyncResponse(Box<ArchivedWorkspaceHeadSyncResponseMessage>) = "workspace.archive.sync.response",
        WorkspaceArchiveUpdate(Box<ArchivedWorkspaceHeadUpdateMessage>) = "workspace.archive.update",
        AgentArchiveSyncResponse(Box<ArchivedAgentHeadSyncResponseMessage>) = "agent.archive.sync.response",
        AgentArchiveUpdate(Box<ArchivedAgentHeadUpdateMessage>) = "agent.archive.update",
        AgentTimelineSetSubscriptionResponse(Box<SetAgentTimelineSubscriptionResponseMessage>) = "agent.timeline.set_subscription.response",
        AgentAttentionRequired(Box<AgentAttentionRequiredMessage>) = "agent_attention_required",
        AgentForkContextResponse(Box<AgentForkContextResponseMessage>) = "agent.fork_context.response",
        CancelAgentResponse(Box<CancelAgentResponseMessage>) = "cancel_agent_response",
        ClearAgentAttentionResponse(Box<ClearAgentAttentionResponseMessage>) = "clear_agent_attention_response",
        WorkspaceCreateResponse(Box<WorkspaceCreateResponse>) = "workspace.create.response",
        AgentCreateResponse(Box<AgentCreateResponse>) = "agent.create.response",
        WorkspaceCreateUpdate(Box<WorkspaceCreationUpdate>) = "workspace.create.update",
        AgentCreateUpdate(Box<AgentCreationUpdate>) = "agent.create.update",
        CreationSubscribeResponse(Box<CreationSubscribeResponse>) = "creation.subscribe.response",
        WorkspaceClearAttentionResponse(Box<WorkspaceClearAttentionResponse>) = "workspace.clear_attention.response",
        WorkspaceMarkUnreadResponse(Box<WorkspaceMarkUnreadResponse>) = "workspace.mark_unread.response",
        SendAgentMessageResponse(Box<SendAgentMessageResponseMessage>) = "send_agent_message_response",
        AgentProviderSwitchResponse(Box<AgentProviderSwitchResponseMessage>) = "agent.provider.switch.response",
        SetVoiceModeResponse(Box<SetVoiceModeResponseMessage>) = "set_voice_mode_response",
        DaemonGetStatusResponse(Box<DaemonGetStatusResponse>) = "daemon.get_status.response",
        DaemonTailscaleSetResponse(Box<DaemonTailscaleSetResponse>) = "daemon.tailscale.set.response",
        DaemonGetPairingOfferResponse(Box<DaemonGetPairingOfferResponse>) = "daemon.get_pairing_offer.response",
        DaemonConfigReloadResponse(Box<DaemonConfigReloadResponse>) = "daemon.config.reload.response",
        DaemonAuthPasswordSetResponse(Box<DaemonAuthPasswordSetResponse>) = "daemon.auth.password.set.response",
        HubManagementDaemonConnectResponse(Box<HubManagementDaemonConnectResponse>) = "hub.management.daemon.connect.response",
        HubManagementDaemonGetStatusResponse(Box<HubManagementDaemonGetStatusResponse>) = "hub.management.daemon.get_status.response",
        HubManagementDaemonDisconnectResponse(Box<HubManagementDaemonDisconnectResponse>) = "hub.management.daemon.disconnect.response",
        HubManagementDaemonPermissionsUpdateResponse(Box<HubManagementDaemonPermissionsUpdateResponse>) = "hub.management.daemon.permissions.update.response",
        DiagnosticsResponse(Box<DiagnosticsResponse>) = "diagnostics.response",
        GetDaemonConfigResponse(Box<GetDaemonConfigResponseMessage>) = "get_daemon_config_response",
        SetDaemonConfigResponse(Box<SetDaemonConfigResponseMessage>) = "set_daemon_config_response",
        ReadProjectConfigResponse(Box<ReadProjectConfigResponseMessage>) = "read_project_config_response",
        WriteProjectConfigResponse(Box<WriteProjectConfigResponseMessage>) = "write_project_config_response",
        SetAgentModeResponse(Box<SetAgentModeResponseMessage>) = "set_agent_mode_response",
        SetAgentModelResponse(Box<SetAgentModelResponseMessage>) = "set_agent_model_response",
        SetAgentThinkingResponse(Box<SetAgentThinkingResponseMessage>) = "set_agent_thinking_response",
        SetAgentFeatureResponse(Box<SetAgentFeatureResponseMessage>) = "set_agent_feature_response",
        AgentConfigApplyResponse(Box<AgentConfigApplyResponseMessage>) = "agent.config.apply.response",
        AgentDetachResponse(Box<AgentDetachResponseMessage>) = "agent.detach.response",
        AgentRewindResponse(Box<AgentRewindResponseMessage>) = "agent.rewind.response",
        UpdateAgentResponse(Box<UpdateAgentResponseMessage>) = "update_agent_response",
        ProjectRenameResponse(Box<ProjectRenameResponse>) = "project.rename.response",
        ProjectIconSetResponse(Box<ProjectIconSetResponse>) = "project.icon.set.response",
        ProjectRemoveResponse(Box<ProjectRemoveResponse>) = "project.remove.response",
        WorkspaceTitleSetResponse(Box<WorkspaceTitleSetResponse>) = "workspace.title.set.response",
        AgentMetadataUpdateResponse(Box<AgentMetadataUpdateResponse>) = "agent.metadata.update.response",
        WorkspaceMetadataUpdateResponse(Box<WorkspaceMetadataUpdateResponse>) = "workspace.metadata.update.response",
        WorkspacePinSetResponse(Box<WorkspacePinSetResponse>) = "workspace.pin.set.response",
        WorkspaceBaseBranchSetResponse(Box<WorkspaceBaseBranchSetResponse>) = "workspace.base_branch.set.response",
        WorkspaceRecoveryInspectResponse(Box<WorkspaceRecoveryInspectResponse>) = "workspace.recovery.inspect.response",
        WorkspaceRecoveryRestoreResponse(Box<WorkspaceRecoveryRestoreResponse>) = "workspace.recovery.restore.response",
        WorkspaceArchiveListResponse(Box<WorkspaceArchiveListResponse>) = "workspace.archive.list.response",
        WorkspaceArchiveUndoResponse(Box<WorkspaceArchiveUndoResponse>) = "workspace.archive.undo.response",
        WorkspaceArchiveInspectResponse(Box<WorkspaceArchiveInspectResponse>) = "workspace.archive.inspect.response",
        WaitForFinishResponse(Box<WaitForFinishResponseMessage>) = "wait_for_finish_response",
        AgentPermissionRequest(Box<AgentPermissionRequestMessage>) = "agent_permission_request",
        AgentPermissionResolved(Box<AgentPermissionResolvedMessage>) = "agent_permission_resolved",
        AgentDeleted(Box<AgentDeletedMessage>) = "agent_deleted",
        AgentArchived(Box<AgentArchivedMessage>) = "agent_archived",
        AgentUnarchiveResponse(Box<AgentUnarchiveResponseMessage>) = "agent.unarchive.response",
        CloseItemsResponse(Box<CloseItemsResponse>) = "close_items_response",
        DiffSubscribeResponse(Box<DiffSubscribeResponse>) = "diff.subscribe.response",
        CheckoutStatusResponse(Box<CheckoutStatusResponse>) = "checkout_status_response",
        CheckoutStatusUpdate(Box<CheckoutStatusUpdate>) = "checkout_status_update",
        CheckoutDiffGetResponse(Box<CheckoutDiffGetResponse>) = "checkout.diff.get.response",
        SubscribeCheckoutDiffResponse(Box<SubscribeCheckoutDiffResponse>) = "subscribe_checkout_diff_response",
        CheckoutDiffUpdate(Box<CheckoutDiffUpdate>) = "checkout_diff_update",
        CheckoutCommitResponse(Box<CheckoutCommitResponse>) = "checkout_commit_response",
        CheckoutMergeResponse(Box<CheckoutMergeResponse>) = "checkout_merge_response",
        CheckoutMergeFromBaseResponse(Box<CheckoutMergeFromBaseResponse>) = "checkout_merge_from_base_response",
        CheckoutPullResponse(Box<CheckoutPullResponse>) = "checkout_pull_response",
        CheckoutPushResponse(Box<CheckoutPushResponse>) = "checkout_push_response",
        CheckoutRefreshResponse(Box<CheckoutRefreshResponse>) = "checkout.refresh.response",
        CheckoutDiscardChangesResponse(Box<CheckoutDiscardChangesResponse>) = "checkout.discard_changes.response",
        CheckoutPrCreateResponse(Box<CheckoutPrCreateResponse>) = "checkout_pr_create_response",
        CheckoutPrMergeResponse(Box<CheckoutPrMergeResponse>) = "checkout_pr_merge_response",
        CheckoutForgeSetAutoMergeResponse(Box<CheckoutForgeSetAutoMergeResponse>) = "checkout.forge.set_auto_merge.response",
        CheckoutGithubSetAutoMergeResponse(Box<CheckoutGithubSetAutoMergeResponse>) = "checkout.github.set_auto_merge.response",
        CheckoutCommitsListResponse(Box<CheckoutCommitsListResponse>) = "checkout.commits.list.response",
        CheckoutWorktreesListResponse(Box<CheckoutWorktreesListResponse>) = "checkout.worktrees.list.response",
        CheckoutCommitsFileDiffResponse(Box<CheckoutCommitFileDiffResponse>) = "checkout.commits.file_diff.response",
        CheckoutForgeGetCheckDetailsResponse(Box<CheckoutForgeGetCheckDetailsResponse>) = "checkout.forge.get_check_details.response",
        CheckoutGithubGetCheckDetailsResponse(Box<CheckoutGithubGetCheckDetailsResponse>) = "checkout.github.get_check_details.response",
        CheckoutPrStatusResponse(Box<CheckoutPrStatusResponse>) = "checkout_pr_status_response",
        PullRequestTimelineResponse(Box<PullRequestTimelineResponse>) = "pull_request_timeline_response",
        CheckoutSwitchBranchResponse(Box<CheckoutSwitchBranchResponse>) = "checkout_switch_branch_response",
        CheckoutRenameBranchResponse(Box<CheckoutRenameBranchResponse>) = "checkout.rename_branch.response",
        StashSaveResponse(Box<StashSaveResponse>) = "stash_save_response",
        StashPopResponse(Box<StashPopResponse>) = "stash_pop_response",
        StashListResponse(Box<StashListResponse>) = "stash_list_response",
        ValidateBranchResponse(Box<ValidateBranchResponse>) = "validate_branch_response",
        BranchSuggestionsResponse(Box<BranchSuggestionsResponse>) = "branch_suggestions_response",
        ForgeSearchResponse(Box<ForgeSearchResponse>) = "forge.search.response",
        GithubSearchResponse(Box<GitHubSearchResponse>) = "github_search_response",
        DirectorySuggestionsResponse(Box<DirectorySuggestionsResponse>) = "directory_suggestions_response",
        PaseoWorktreeListResponse(Box<PaseoWorktreeListResponse>) = "paseo_worktree_list_response",
        PaseoWorktreeArchiveResponse(Box<PaseoWorktreeArchiveResponse>) = "paseo_worktree_archive_response",
        CreatePaseoWorktreeResponse(Box<CreatePaseoWorktreeResponse>) = "create_paseo_worktree_response",
        FileExplorerResponse(Box<FileExplorerResponse>) = "file_explorer_response",
        FsFileSubscribeResponse(Box<FileSubscribeResponse>) = "fs.file.subscribe.response",
        FsFileUnsubscribeResponse(Box<FileUnsubscribeResponse>) = "fs.file.unsubscribe.response",
        FsFileWriteResponse(Box<FileWriteResponse>) = "fs.file.write.response",
        FsEntryCreateResponse(Box<FileEntryCreateResponse>) = "fs.entry.create.response",
        FsEntryRenameResponse(Box<FileEntryRenameResponse>) = "fs.entry.rename.response",
        FsEntryDuplicateResponse(Box<FileEntryDuplicateResponse>) = "fs.entry.duplicate.response",
        FsEntryDeleteResponse(Box<FileEntryDeleteResponse>) = "fs.entry.delete.response",
        FsFileUpdate(Box<FileUpdate>) = "fs.file.update",
        ProjectIconResponse(Box<ProjectIconResponse>) = "project_icon_response",
        ProjectIconGetResponse(Box<ProjectIconGetResponse>) = "project.icon.get.response",
        FileDownloadTokenResponse(Box<FileDownloadTokenResponse>) = "file_download_token_response",
        FileUploadResponse(Box<FileUploadResponse>) = "file.upload.response",
        ListProviderModelsResponse(Box<ListProviderModelsResponseMessage>) = "list_provider_models_response",
        ListProviderModesResponse(Box<ListProviderModesResponseMessage>) = "list_provider_modes_response",
        ListProviderFeaturesResponse(Box<ListProviderFeaturesResponseMessage>) = "list_provider_features_response",
        ProviderControlsListResponse(Box<ProviderControlsListResponseMessage>) = "provider.controls.list.response",
        ListAvailableProvidersResponse(Box<ListAvailableProvidersResponse>) = "list_available_providers_response",
        GetProvidersSnapshotResponse(Box<GetProvidersSnapshotResponseMessage>) = "get_providers_snapshot_response",
        ProvidersSnapshotUpdate(Box<ProvidersSnapshotUpdateMessage>) = "providers_snapshot_update",
        RefreshProvidersSnapshotResponse(Box<RefreshProvidersSnapshotResponseMessage>) = "refresh_providers_snapshot_response",
        ProviderDiagnosticResponse(Box<ProviderDiagnosticResponseMessage>) = "provider_diagnostic_response",
        ProviderInstallationInspectResponse(Box<ProviderInstallationInspectResponseMessage>) = "provider.installation.inspect.response",
        ProviderInstallationCheckUpdatesResponse(Box<ProviderInstallationCheckUpdatesResponseMessage>) = "provider.installation.check_updates.response",
        ProviderInstallationUpdateResponse(Box<ProviderInstallationUpdateResponseMessage>) = "provider.installation.update.response",
        ProviderInstallationUpdateSubscribeResponse(Box<ProviderInstallationUpdateSubscribeResponseMessage>) = "provider.installation.update.subscribe.response",
        ProviderInstallationUpdateProgress(Box<ProviderInstallationUpdateProgressMessage>) = "provider.installation.update.progress",
        ProviderInstallationUpdateCleared(Box<ProviderInstallationUpdateClearedMessage>) = "provider.installation.update.cleared",
        ProviderUsageListResponse(Box<ProviderUsageListResponseMessage>) = "provider.usage.list.response",
        UsageListReportsUpdate(Box<UsageListReportsUpdateMessage>) = "usage.list_reports.update",
        UsageListReportsResponse(Box<UsageListReportsResponseMessage>) = "usage.list_reports.response",
        ListCommandsResponse(Box<ListCommandsResponse>) = "list_commands_response",
        ListTerminalsResponse(Box<ListTerminalsResponse>) = "list_terminals_response",
        TerminalsChanged(Box<TerminalsChanged>) = "terminals_changed",
        CreateTerminalResponse(Box<CreateTerminalResponse>) = "create_terminal_response",
        TerminalRenameResponse(Box<RenameTerminalResponse>) = "terminal.rename.response",
        SubscribeTerminalResponse(Box<SubscribeTerminalResponse>) = "subscribe_terminal_response",
        KillTerminalResponse(Box<KillTerminalResponse>) = "kill_terminal_response",
        CaptureTerminalResponse(Box<CaptureTerminalResponse>) = "capture_terminal_response",
        TerminalStreamExit(Box<TerminalStreamExit>) = "terminal_stream_exit",
        TerminalAttentionRequired(Box<TerminalAttentionRequired>) = "terminal_attention_required",
        PluginNotification(Box<PluginNotificationMessage>) = "plugin.notification",
        ChatCreateResponse(Box<ChatCreateResponse>) = "chat/create/response",
        ChatListResponse(Box<ChatListResponse>) = "chat/list/response",
        ChatInspectResponse(Box<ChatInspectResponse>) = "chat/inspect/response",
        ChatDeleteResponse(Box<ChatDeleteResponse>) = "chat/delete/response",
        ChatPostResponse(Box<ChatPostResponse>) = "chat/post/response",
        ChatReadResponse(Box<ChatReadResponse>) = "chat/read/response",
        ChatWaitResponse(Box<ChatWaitResponse>) = "chat/wait/response",
        ScheduleCreateResponse(Box<ScheduleCreateResponse>) = "schedule/create/response",
        ScheduleListResponse(Box<ScheduleListResponse>) = "schedule/list/response",
        SpeechLocalModelsListResponse(Box<SpeechLocalModelsListResponse>) = "speech.local_models.list.response",
        SpeechLocalModelsDownloadResponse(Box<SpeechLocalModelsDownloadResponse>) = "speech.local_models.download.response",
        SpeechLocalModelsDeleteResponse(Box<SpeechLocalModelsDeleteResponse>) = "speech.local_models.delete.response",
        ScheduleInspectResponse(Box<ScheduleInspectResponse>) = "schedule/inspect/response",
        ScheduleLogsResponse(Box<ScheduleLogsResponse>) = "schedule/logs/response",
        SchedulePauseResponse(Box<SchedulePauseResponse>) = "schedule/pause/response",
        ScheduleResumeResponse(Box<ScheduleResumeResponse>) = "schedule/resume/response",
        ScheduleDeleteResponse(Box<ScheduleDeleteResponse>) = "schedule/delete/response",
        ScheduleRunOnceResponse(Box<ScheduleRunOnceResponse>) = "schedule/run-once/response",
        ScheduleUpdateResponse(Box<ScheduleUpdateResponse>) = "schedule/update/response",
        LoopRunResponse(Box<LoopRunResponse>) = "loop/run/response",
        LoopListResponse(Box<LoopListResponse>) = "loop/list/response",
        LoopInspectResponse(Box<LoopInspectResponse>) = "loop/inspect/response",
        LoopLogsResponse(Box<LoopLogsResponse>) = "loop/logs/response",
        LoopStopResponse(Box<LoopStopResponse>) = "loop/stop/response",
        DaemonUpdateProgress(Box<DaemonUpdateProgressMessage>) = "daemon.update.progress",
        DaemonUpdateResponse(Box<DaemonUpdateResponse>) = "daemon.update.response",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonClientsListResponse {
    pub r#type: DaemonClientsListResponseType,
    pub payload: DaemonClientsListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonSessionSummary {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    #[serde(rename = "deviceKey", default, skip_serializing_if = "Option::is_none")]
    pub device_key: Option<String>,
    #[serde(rename = "principalId")]
    pub principal_id: String,
    #[serde(rename = "isCurrentSession")]
    pub is_current_session: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub name: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub platform: Option<String>,
    #[serde(rename = "clientType")]
    pub client_type: WSClientType,
    #[serde(
        rename = "appKind",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub app_kind: Option<Option<String>>,
    #[serde(
        rename = "osName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub os_name: Option<Option<String>>,
    #[serde(
        rename = "osVersion",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub os_version: Option<Option<String>>,
    #[serde(
        rename = "deviceModel",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub device_model: Option<Option<String>>,
    #[serde(
        rename = "browserName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub browser_name: Option<Option<String>>,
    #[serde(rename = "appVersion", deserialize_with = "crate::wire::required")]
    pub app_version: Option<String>,
    pub transport: DaemonSessionTransport,
    #[serde(
        rename = "remoteIp",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub remote_ip: Option<Option<String>>,
    #[serde(
        rename = "ipSource",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub ip_source: Option<Option<DaemonSessionIpSource>>,
    #[serde(
        rename = "authMethod",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub auth_method: Option<Option<String>>,
    #[serde(
        rename = "viaSessionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub via_session_id: Option<String>,
    #[serde(
        rename = "servesHostLink",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub serves_host_link: Option<bool>,
    pub permissions: Vec<DaemonPermission>,
    #[serde(rename = "connectedAt")]
    pub connected_at: String,
    #[serde(rename = "socketCount")]
    pub socket_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonSessionTransport {
    #[serde(rename = "local_ipc")]
    LocalIpc,
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "tailscale")]
    Tailscale,
    #[serde(rename = "direct")]
    Direct,
    #[serde(rename = "relay")]
    Relay,
    #[serde(rename = "via")]
    Via,
    #[serde(rename = "hub")]
    Hub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonSessionIpSource {
    #[serde(rename = "direct")]
    Direct,
    #[serde(rename = "relay")]
    Relay,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonClientsChanged {
    pub r#type: DaemonClientsChangedType,
    pub payload: DaemonClientsChangedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsListResponse {
    pub r#type: HostsListResponseType,
    pub payload: HostsListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostDirectory {
    #[serde(rename = "self")]
    pub self_: HostDirectorySelf,
    pub hosts: Vec<HostSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostSummary {
    #[serde(rename = "registrationId")]
    pub registration_id: String,
    #[serde(rename = "serverId", deserialize_with = "crate::wire::required")]
    pub server_id: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub label: Option<String>,
    pub source: HostSummarySource,
    pub metadata: IndexMap<String, String>,
    pub enabled: bool,
    pub status: HostSummaryStatus,
    #[serde(rename = "targetDescription")]
    pub target_description: String,
    #[serde(rename = "lastOnlineAt", deserialize_with = "crate::wire::required")]
    pub last_online_at: Option<String>,
    #[serde(rename = "nextRetryAt", deserialize_with = "crate::wire::required")]
    pub next_retry_at: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<HostSummaryError>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub version: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<DaemonPermission>>,
    #[serde(
        rename = "connectedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub connected_at: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsChanged {
    pub r#type: HostsChangedType,
    pub payload: HostsChangedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsAddResponse {
    pub r#type: HostsAddResponseType,
    pub payload: HostsAddResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsUpdateResponse {
    pub r#type: HostsUpdateResponseType,
    pub payload: HostsUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRemoveResponse {
    pub r#type: HostsRemoveResponseType,
    pub payload: HostsRemoveResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsLinkOpenResponse {
    pub r#type: HostsLinkOpenResponseType,
    pub payload: HostsLinkOpenResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteOpenResponse {
    pub r#type: HostsRouteOpenResponseType,
    pub payload: HostsRouteOpenResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteFrame {
    pub r#type: HostsRouteFrameType,
    pub payload: HostsRouteFramePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteClosed {
    pub r#type: HostsRouteClosedType,
    pub payload: HostsRouteClosedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelProvidersListResponse {
    pub r#type: TunnelProvidersListResponseType,
    pub payload: TunnelProvidersListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelProviderInfo {
    pub id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "docsUrl", default, skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    pub availability: TunnelProviderAvailability,
}

crate::wire::tagged_union! {
    pub enum TunnelProviderAvailability by "status" {
        Available(Box<TunnelProviderAvailabilityAvailable>) = "available",
        Unavailable(Box<TunnelProviderAvailabilityUnavailable>) = "unavailable",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposuresListResponse {
    pub r#type: TunnelExposuresListResponseType,
    pub payload: TunnelExposuresListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposure {
    pub id: String,
    #[serde(rename = "providerId")]
    pub provider_id: String,
    pub target: TunnelExposureTarget,
    pub state: TunnelExposureState,
    #[serde(deserialize_with = "crate::wire::required")]
    pub url: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub stability: Option<TunnelStability>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub detail: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureTarget {
    pub host: String,
    pub port: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TunnelExposureState {
    #[serde(rename = "connecting")]
    Connecting,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "reconnecting")]
    Reconnecting,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "closed")]
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TunnelStability {
    #[serde(rename = "ephemeral")]
    Ephemeral,
    #[serde(rename = "stable")]
    Stable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureChanged {
    pub r#type: TunnelExposureChangedType,
    pub payload: TunnelExposureChangedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureOpenResponse {
    pub r#type: TunnelExposureOpenResponseType,
    pub payload: TunnelExposureOpenResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureCloseResponse {
    pub r#type: TunnelExposureCloseResponseType,
    pub payload: TunnelExposureCloseResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerGetStatusResponse {
    pub r#type: McpServerGetStatusResponseType,
    pub payload: McpServerGetStatusResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerStatus {
    pub enabled: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub tunnel: Option<McpServerTunnelStatus>,
    #[serde(rename = "publicUrl", deserialize_with = "crate::wire::required")]
    pub public_url: Option<String>,
    #[serde(rename = "mcpUrls")]
    pub mcp_urls: Vec<String>,
    pub auth: McpServerAuthSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerTunnelStatus {
    #[serde(rename = "providerId")]
    pub provider_id: String,
    pub state: TunnelExposureState,
    #[serde(deserialize_with = "crate::wire::required")]
    pub url: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub stability: Option<TunnelStability>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub detail: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerAuthSettings {
    #[serde(rename = "bearerTokens")]
    pub bearer_tokens: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<bool>,
    #[serde(rename = "defaultPermissions")]
    pub default_permissions: Vec<DaemonPermission>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerStatusChanged {
    pub r#type: McpServerStatusChangedType,
    pub payload: McpServerStatusChangedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerConfigureResponse {
    pub r#type: McpServerConfigureResponseType,
    pub payload: McpServerConfigureResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerAccessListResponse {
    pub r#type: McpServerAccessListResponseType,
    pub payload: McpServerAccessListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerCredential {
    pub id: String,
    pub label: String,
    #[serde(rename = "authKind", default, skip_serializing_if = "Option::is_none")]
    pub auth_kind: Option<McpServerAuthKind>,
    #[serde(
        rename = "redirectHost",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub redirect_host: Option<Option<String>>,
    pub permissions: Vec<DaemonPermission>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "lastUsedAt", deserialize_with = "crate::wire::required")]
    pub last_used_at: Option<String>,
    #[serde(rename = "expiresAt", deserialize_with = "crate::wire::required")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum McpServerAuthKind {
    #[serde(rename = "token")]
    Token,
    #[serde(rename = "oauth")]
    Oauth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApproval {
    pub id: String,
    #[serde(rename = "clientName")]
    pub client_name: String,
    #[serde(rename = "redirectHost")]
    pub redirect_host: String,
    #[serde(rename = "verificationCode")]
    pub verification_code: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerAccessChanged {
    pub r#type: McpServerAccessChangedType,
    pub payload: McpServerAccessChangedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerTokensCreateResponse {
    pub r#type: McpServerTokensCreateResponseType,
    pub payload: McpServerTokensCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerCredentialsRevokeResponse {
    pub r#type: McpServerCredentialsRevokeResponseType,
    pub payload: McpServerCredentialsRevokeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApprovalsDecideResponse {
    pub r#type: McpServerApprovalsDecideResponseType,
    pub payload: McpServerApprovalsDecideResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApprovalCodesCreateResponse {
    pub r#type: McpServerApprovalCodesCreateResponseType,
    pub payload: McpServerApprovalCodesCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkTunnelCreateTicketResponse {
    pub r#type: NetworkTunnelCreateTicketResponseType,
    pub payload: NetworkTunnelCreateTicketResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserHostRegisterResponse {
    pub r#type: BrowserHostRegisterResponseType,
    pub payload: BrowserHostRegisterResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionReleaseResponse {
    pub r#type: SubscriptionReleaseResponseType,
    pub payload: SubscriptionReleaseResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionEventsSetSubscriptionResponse {
    pub r#type: SessionEventsSetSubscriptionResponseType,
    pub payload: SessionEventsSetSubscriptionResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateResponse {
    pub r#type: HubExecutionAgentCreateResponseType,
    pub payload: HubExecutionAgentCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSnapshotPayload {
    pub id: String,
    pub provider: String,
    pub cwd: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<AgentFeature>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<Vec<AgentOptionControl>>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "effectiveThinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub effective_thinking_option_id: Option<Option<String>>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(
        rename = "lastUserMessageAt",
        deserialize_with = "crate::wire::required"
    )]
    pub last_user_message_at: Option<String>,
    pub status: AgentStatus,
    #[serde(
        rename = "backgroundWork",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub background_work: Option<AgentBackgroundWorkSummary>,
    #[serde(rename = "waitingOn", default, skip_serializing_if = "Option::is_none")]
    pub waiting_on: Option<i64>,
    #[serde(
        rename = "localWaitingOn",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub local_waiting_on: Option<i64>,
    #[serde(
        rename = "activeTurn",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub active_turn: Option<Option<AgentSnapshotPayloadActiveTurn>>,
    #[serde(
        rename = "nextTurnPending",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub next_turn_pending: Option<bool>,
    pub capabilities: AgentSnapshotPayloadCapabilities,
    #[serde(rename = "currentModeId", deserialize_with = "crate::wire::required")]
    pub current_mode_id: Option<String>,
    #[serde(rename = "availableModes")]
    pub available_modes: Vec<AgentMode>,
    #[serde(rename = "pendingPermissions")]
    pub pending_permissions: Vec<AgentPermissionRequestPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub persistence: Option<Option<ResumeAgentRequestMessageHandle>>,
    #[serde(
        rename = "runtimeInfo",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub runtime_info: Option<AgentSnapshotPayloadRuntimeInfo>,
    #[serde(
        rename = "usageScopeKey",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub usage_scope_key: Option<String>,
    #[serde(rename = "lastUsage", default, skip_serializing_if = "Option::is_none")]
    pub last_usage: Option<AgentSnapshotPayloadLastUsage>,
    #[serde(
        rename = "sessionMetrics",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub session_metrics: Option<Vec<AgentMetric>>,
    #[serde(rename = "lastError", default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "requiresAttention",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_attention: Option<bool>,
    #[serde(
        rename = "attentionReason",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub attention_reason: Option<Option<AgentSnapshotPayloadAttentionReason>>,
    #[serde(
        rename = "attentionTimestamp",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub attention_timestamp: Option<Option<String>>,
    #[serde(
        rename = "archivedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub archived_at: Option<Option<String>>,
    #[serde(
        rename = "providerUnavailable",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_unavailable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
}

crate::wire::tagged_union! {
    pub enum AgentFeature by "type" {
        Toggle(Box<AgentFeatureToggle>) = "toggle",
        Select(Box<AgentFeatureSelect>) = "select",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentFeatureToggle {
    pub r#type: AgentFeatureToggleType,
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub value: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentFeatureSelect {
    pub r#type: AgentFeatureSelectType,
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(
        rename = "desktopTrigger",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub desktop_trigger: Option<AgentFeatureSelectDesktopTrigger>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub value: Option<String>,
    pub options: Vec<AgentFeatureSelectOptionsItem>,
}

crate::wire::tagged_union! {
    pub enum AgentOptionControl by "type" {
        Toggle(Box<AgentOptionToggleControl>) = "toggle",
        Select(Box<AgentOptionSelectControl>) = "select",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentOptionToggleControl {
    pub r#type: AgentOptionToggleControlType,
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(
        rename = "defaultValue",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_value: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentOptionSelectControl {
    pub r#type: AgentOptionSelectControlType,
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(
        rename = "desktopTrigger",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub desktop_trigger: Option<AgentOptionSelectControlDesktopTrigger>,
    #[serde(
        rename = "defaultValue",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_value: Option<String>,
    pub choices: Vec<AgentOptionChoice>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentOptionChoice {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkSummary {
    pub count: i64,
    #[serde(
        rename = "runningCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub running_count: Option<i64>,
    #[serde(
        rename = "heartbeatCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub heartbeat_count: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMode {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(rename = "colorTier", default, skip_serializing_if = "Option::is_none")]
    pub color_tier: Option<String>,
    #[serde(
        rename = "isUnattended",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_unattended: Option<bool>,
    /// Paseo sends this field, but its schema does not mention it.
    #[serde(
        rename = "permissionTier",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub permission_tier: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayload {
    pub id: String,
    pub provider: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<AgentPermissionRequestPayloadMcp>,
    pub kind: AgentPermissionRequestPayloadKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<AgentPermissionRequestPayloadDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<Vec<IndexMap<String, Value>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<AgentPermissionRequestPayloadActionsItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMetric {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<AgentMetricTone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentValidateResponse {
    pub r#type: HubExecutionAgentValidateResponseType,
    pub payload: HubExecutionAgentValidateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentValidationIssue {
    pub path: Vec<HubExecutionAgentValidationIssuePathItem>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionControlResponse {
    pub r#type: HubExecutionControlResponseType,
    pub payload: HubExecutionControlResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentUpdate {
    pub r#type: HubExecutionAgentUpdateType,
    pub payload: HubExecutionAgentUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentStream {
    pub r#type: HubExecutionAgentStreamType,
    pub payload: HubExecutionAgentStreamPayload,
}

crate::wire::tagged_union! {
    pub enum AgentStreamEventPayload by "type" {
        ThreadStarted(Box<AgentStreamEventPayloadThreadStarted>) = "thread_started",
        TurnStarted(Box<AgentStreamEventPayloadTurnStarted>) = "turn_started",
        TurnCompleted(Box<AgentStreamEventPayloadTurnCompleted>) = "turn_completed",
        TurnFailed(Box<AgentStreamEventPayloadTurnFailed>) = "turn_failed",
        TurnCanceled(Box<AgentStreamEventPayloadTurnCanceled>) = "turn_canceled",
        Timeline(Box<AgentStreamEventPayloadTimeline>) = "timeline",
        PermissionRequested(Box<AgentStreamEventPayloadPermissionRequested>) = "permission_requested",
        PermissionResolved(Box<AgentStreamEventPayloadPermissionResolved>) = "permission_resolved",
        AttentionRequired(Box<AgentStreamEventPayloadAttentionRequired>) = "attention_required",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentTimelineItemPayload {
    UserMessage(Box<AgentTimelineItemPayloadUserMessage>),
    AssistantMessage(Box<AgentTimelineItemPayloadAssistantMessage>),
    Reasoning(Box<AgentTimelineItemPayloadReasoning>),
    Option(AgentTimelineItemPayloadOption),
    Todo(Box<AgentTimelineItemPayloadTodo>),
    Error(Box<AgentTimelineItemPayloadError>),
    Notification(Box<AgentTimelineItemPayloadNotification>),
    Compaction(Box<AgentTimelineItemPayloadCompaction>),
    Plugin(Box<AgentTimelineItemPayloadPlugin>),
    ProviderSwitch(Box<AgentTimelineItemPayloadProviderSwitch>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UploadedImage {
    pub id: String,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub size: i64,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMessage {
    pub event: AgentMessageEvent,
    pub sender: AgentMessageSender,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationExecuteRequest {
    pub r#type: BrowserAutomationExecuteRequestType,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    pub command: BrowserAutomationCommand,
}

crate::wire::tagged_union! {
    pub enum BrowserAutomationCommand by "command" {
        ListTabs(Box<BrowserAutomationListTabsCommand>) = "list_tabs",
        NewTab(Box<BrowserAutomationNewTabCommand>) = "new_tab",
        Snapshot(Box<BrowserAutomationSnapshotCommand>) = "snapshot",
        Click(Box<BrowserAutomationClickCommand>) = "click",
        Fill(Box<BrowserAutomationFillCommand>) = "fill",
        Wait(Box<BrowserAutomationWaitCommand>) = "wait",
        Type(Box<BrowserAutomationTypeCommand>) = "type",
        Keypress(Box<BrowserAutomationKeypressCommand>) = "keypress",
        Navigate(Box<BrowserAutomationNavigateCommand>) = "navigate",
        Back(Box<BrowserAutomationBackCommand>) = "back",
        Forward(Box<BrowserAutomationForwardCommand>) = "forward",
        Reload(Box<BrowserAutomationReloadCommand>) = "reload",
        Screenshot(Box<BrowserAutomationScreenshotCommand>) = "screenshot",
        Upload(Box<BrowserAutomationUploadCommand>) = "upload",
        Select(Box<BrowserAutomationSelectCommand>) = "select",
        Hover(Box<BrowserAutomationHoverCommand>) = "hover",
        Drag(Box<BrowserAutomationDragCommand>) = "drag",
        Logs(Box<BrowserAutomationLogsCommand>) = "logs",
        Evaluate(Box<BrowserAutomationEvaluateCommand>) = "evaluate",
        Scroll(Box<BrowserAutomationScrollCommand>) = "scroll",
        Resize(Box<BrowserAutomationResizeCommand>) = "resize",
        CloseTab(Box<BrowserAutomationCloseTabCommand>) = "close_tab",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationListTabsCommand {
    pub command: BrowserAutomationListTabsCommandCommand,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<BrowserAutomationListTabsCommandArgs>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNewTabCommand {
    pub command: BrowserAutomationNewTabCommandCommand,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<BrowserAutomationNewTabCommandArgs>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSnapshotCommand {
    pub command: BrowserAutomationSnapshotCommandCommand,
    pub args: BrowserAutomationSnapshotCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationClickCommand {
    pub command: BrowserAutomationClickCommandCommand,
    pub args: BrowserAutomationClickCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationFillCommand {
    pub command: BrowserAutomationFillCommandCommand,
    pub args: BrowserAutomationFillCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationWaitCommand {
    pub command: BrowserAutomationWaitCommandCommand,
    pub args: BrowserAutomationWaitCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationTypeCommand {
    pub command: BrowserAutomationTypeCommandCommand,
    pub args: BrowserAutomationTypeCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationKeypressCommand {
    pub command: BrowserAutomationKeypressCommandCommand,
    pub args: BrowserAutomationKeypressCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNavigateCommand {
    pub command: BrowserAutomationNavigateCommandCommand,
    pub args: BrowserAutomationNavigateCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationBackCommand {
    pub command: BrowserAutomationBackCommandCommand,
    pub args: BrowserAutomationSnapshotCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationForwardCommand {
    pub command: BrowserAutomationForwardCommandCommand,
    pub args: BrowserAutomationSnapshotCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationReloadCommand {
    pub command: BrowserAutomationReloadCommandCommand,
    pub args: BrowserAutomationSnapshotCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationScreenshotCommand {
    pub command: BrowserAutomationScreenshotCommandCommand,
    pub args: BrowserAutomationScreenshotCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationUploadCommand {
    pub command: BrowserAutomationUploadCommandCommand,
    pub args: BrowserAutomationUploadCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSelectCommand {
    pub command: BrowserAutomationSelectCommandCommand,
    pub args: BrowserAutomationSelectCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationHoverCommand {
    pub command: BrowserAutomationHoverCommandCommand,
    pub args: BrowserAutomationHoverCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationDragCommand {
    pub command: BrowserAutomationDragCommandCommand,
    pub args: BrowserAutomationDragCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationLogsCommand {
    pub command: BrowserAutomationLogsCommandCommand,
    pub args: BrowserAutomationLogsCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationEvaluateCommand {
    pub command: BrowserAutomationEvaluateCommandCommand,
    pub args: BrowserAutomationEvaluateCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationScrollCommand {
    pub command: BrowserAutomationScrollCommandCommand,
    pub args: BrowserAutomationScrollCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationResizeCommand {
    pub command: BrowserAutomationResizeCommandCommand,
    pub args: BrowserAutomationResizeCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationCloseTabCommand {
    pub command: BrowserAutomationCloseTabCommandCommand,
    pub args: BrowserAutomationSnapshotCommandArgs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginCatalogGetResponse {
    pub r#type: PluginCatalogGetResponseType,
    pub payload: PluginCatalogGetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRequirements {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paseo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListResponse {
    pub r#type: PluginListResponseType,
    pub payload: PluginListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub path: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    pub status: PluginStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PluginListItemSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npm: Option<PluginNpmInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installation: Option<PluginInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "disabled")]
    Disabled,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNpmInstallation {
    #[serde(rename = "packageName")]
    pub package_name: String,
    #[serde(rename = "requestedSpec")]
    pub requested_spec: String,
    pub version: String,
    pub integrity: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginInstallation {
    pub identity: PluginSourceIdentity,
    #[serde(
        rename = "currentRevision",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub current_revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginLogsGetResponse {
    pub r#type: PluginLogsGetResponseType,
    pub payload: PluginLogsGetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginLogEntry {
    pub sequence: i64,
    pub timestamp: String,
    pub stream: PluginLogEntryStream,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDirectoryInstallResponse {
    pub r#type: PluginDirectoryInstallResponseType,
    pub payload: PluginDirectoryInstallResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDirectoryInspectResponse {
    pub r#type: PluginDirectoryInspectResponseType,
    pub payload: PluginDirectoryInspectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceInstallResponse {
    pub r#type: PluginSourceInstallResponseType,
    pub payload: PluginSourceInstallResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceStatusResponse {
    pub r#type: PluginSourceStatusResponseType,
    pub payload: PluginSourceStatusResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceStatusItem {
    pub id: String,
    pub source: PluginSourceStatusItemSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npm: Option<PluginNpmInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installation: Option<PluginInstallation>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(
        rename = "currentCommit",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub current_commit: Option<String>,
    #[serde(
        rename = "latestCommit",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub latest_commit: Option<String>,
    #[serde(
        rename = "commitsBehind",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub commits_behind: Option<i64>,
    #[serde(
        rename = "updateAvailable",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub update_available: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryListResponse {
    pub r#type: PluginRegistryListResponseType,
    pub payload: PluginRegistryListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingIndex {
    #[serde(rename = "schemaVersion")]
    pub schema_version: i64,
    pub registry: PluginListingIndexRegistry,
    pub categories: Vec<PluginListingIndexCategoriesItem>,
    pub plugins: Vec<PluginListing>,
    pub featured: Vec<String>,
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListing {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translations: Option<IndexMap<String, PluginListingTranslation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirements: Option<PluginRequirementsSummary>,
    pub categories: Vec<String>,
    pub author: PluginListingAuthor,
    pub repository: PluginListingRepository,
    pub artifact: PluginListingArtifact,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub media: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<PluginActionLink>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funding: Option<Vec<PluginFundingLink>>,
    #[serde(
        rename = "scorecardSummary",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub scorecard_summary: Option<PluginScorecardSummary>,
    #[serde(rename = "submittedAt")]
    pub submitted_at: String,
    #[serde(rename = "reviewedAt")]
    pub reviewed_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "publishedAt")]
    pub published_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installs: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingTranslation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRequirementsSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paseo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginActionLink {
    pub label: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginFundingLink {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginScorecardSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<PluginScorecardSummaryHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<PluginScorecardSummaryReview>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryGetResponse {
    pub r#type: PluginRegistryGetResponseType,
    pub payload: PluginRegistryGetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingDetail {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translations: Option<IndexMap<String, PluginListingTranslation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirements: Option<PluginRequirementsSummary>,
    pub categories: Vec<String>,
    pub author: PluginListingAuthor,
    pub repository: PluginListingRepository,
    pub artifact: PluginListingArtifact,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub media: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<PluginActionLink>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funding: Option<Vec<PluginFundingLink>>,
    #[serde(
        rename = "scorecardSummary",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub scorecard_summary: Option<PluginScorecardSummary>,
    #[serde(rename = "submittedAt")]
    pub submitted_at: String,
    #[serde(rename = "reviewedAt")]
    pub reviewed_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "publishedAt")]
    pub published_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installs: Option<i64>,
    pub readme: String,
    #[serde(
        rename = "overviewTranslations",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub overview_translations: Option<IndexMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<PluginHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<PluginReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<PluginRevision>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginHealth {
    pub grade: String,
    pub summary: String,
    pub signals: Vec<PluginHealthSignal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginHealthSignal {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginReview {
    pub status: String,
    pub score: i64,
    #[serde(
        rename = "reviewedAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub reviewed_at: Option<String>,
    #[serde(rename = "reviewUrl", default, skip_serializing_if = "Option::is_none")]
    pub review_url: Option<String>,
    #[serde(rename = "policyUrl", default, skip_serializing_if = "Option::is_none")]
    pub policy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<String>>,
    pub notes: Vec<PluginReviewItem>,
    pub passed: Vec<PluginReviewItem>,
    pub capabilities: Vec<PluginReviewItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginReviewItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRevision {
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(rename = "publishedAt")]
    pub published_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(rename = "reviewUrl", default, skip_serializing_if = "Option::is_none")]
    pub review_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceUpdateResponse {
    pub r#type: PluginSourceUpdateResponseType,
    pub payload: PluginSourceUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceUpdateItem {
    pub id: String,
    #[serde(rename = "previousCommit")]
    pub previous_commit: String,
    #[serde(rename = "currentCommit")]
    pub current_commit: String,
    pub commits: i64,
    pub updated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdatePreviewResponse {
    pub r#type: PluginUpdatePreviewResponseType,
    pub payload: PluginUpdatePreviewResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdatePreview {
    pub id: String,
    pub outcome: PluginUpdatePreviewOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<PluginInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<PluginUpdateTarget>,
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<PluginUpdateProposal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateApplyResponse {
    pub r#type: PluginUpdateApplyResponseType,
    pub payload: PluginUpdateApplyResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateResult {
    pub id: String,
    pub outcome: PluginUpdateResultOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginListItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginReloadResponse {
    pub r#type: PluginReloadResponseType,
    pub payload: PluginReloadResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginEnableResponse {
    pub r#type: PluginEnableResponseType,
    pub payload: PluginEnableResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDisableResponse {
    pub r#type: PluginDisableResponseType,
    pub payload: PluginDisableResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSetRequiredResponse {
    pub r#type: PluginSetRequiredResponseType,
    pub payload: PluginSetRequiredResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRemoveResponse {
    pub r#type: PluginRemoveResponseType,
    pub payload: PluginRemoveResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcInvokeResponse {
    pub r#type: PluginRpcInvokeResponseType,
    pub payload: PluginRpcInvokeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcSubscribeResponse {
    pub r#type: PluginRpcSubscribeResponseType,
    pub payload: PluginRpcSubscribeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcEvent {
    pub r#type: PluginRpcEventType,
    pub payload: PluginRpcEventPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcClosed {
    pub r#type: PluginRpcClosedType,
    pub payload: PluginRpcClosedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineAppendResponse {
    pub r#type: AgentTimelineAppendResponseType,
    pub payload: AgentTimelineAppendResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsGetStatusResponse {
    pub r#type: AgentSkillsGetStatusResponseType,
    pub payload: AgentSkillsGetStatusResponsePayload,
}

crate::wire::tagged_union! {
    pub enum AgentSkillOperation by "kind" {
        Add(Box<AgentSkillOperationAdd>) = "add",
        Update(Box<AgentSkillOperationUpdate>) = "update",
        Delete(Box<AgentSkillOperationDelete>) = "delete",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsReconcileResponse {
    pub r#type: AgentSkillsReconcileResponseType,
    pub payload: AgentSkillsReconcileResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsUninstallResponse {
    pub r#type: AgentSkillsUninstallResponseType,
    pub payload: AgentSkillsUninstallResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsSaveSelectionResponse {
    pub r#type: AgentSkillsSaveSelectionResponseType,
    pub payload: AgentSkillsSaveSelectionResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsConfirmation {
    pub removals: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsImportLegacySelectionResponse {
    pub r#type: AgentSkillsImportLegacySelectionResponseType,
    pub payload: AgentSkillsImportLegacySelectionResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityLogMessage {
    pub r#type: ActivityLogMessageType,
    pub payload: ActivityLogPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityLogPayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub id: String,
    pub timestamp: String,
    pub r#type: ActivityLogPayloadType,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantChunkMessage {
    pub r#type: AssistantChunkMessageType,
    pub payload: AssistantChunkMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioOutputMessage {
    pub r#type: AudioOutputMessageType,
    pub payload: AudioOutputMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionResultMessage {
    pub r#type: TranscriptionResultMessageType,
    pub payload: TranscriptionResultMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceInputStateMessage {
    pub r#type: VoiceInputStateMessageType,
    pub payload: VoiceInputStateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamAckMessage {
    pub r#type: DictationStreamAckMessageType,
    pub payload: DictationStreamAckMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamFinishAcceptedMessage {
    pub r#type: DictationStreamFinishAcceptedMessageType,
    pub payload: DictationStreamFinishAcceptedMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamPartialMessage {
    pub r#type: DictationStreamPartialMessageType,
    pub payload: DictationStreamPartialMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamFinalMessage {
    pub r#type: DictationStreamFinalMessageType,
    pub payload: DictationStreamFinalMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamErrorMessage {
    pub r#type: DictationStreamErrorMessageType,
    pub payload: DictationStreamErrorMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusMessage {
    pub r#type: StatusMessageType,
    pub payload: StatusMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PongMessage {
    pub r#type: PongMessageType,
    pub payload: PongMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushUnregisterResponse {
    pub r#type: PushUnregisterResponseType,
    pub payload: PushUnregisterResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcErrorMessage {
    pub r#type: RpcErrorMessageType,
    pub payload: RpcErrorMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactMessage {
    pub r#type: ArtifactMessageType,
    pub payload: ArtifactMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUpdateMessage {
    pub r#type: AgentUpdateMessageType,
    pub payload: AgentUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectPlacementPayload {
    #[serde(rename = "projectKey")]
    pub project_key: String,
    #[serde(rename = "projectName")]
    pub project_name: String,
    #[serde(
        rename = "workspaceName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub workspace_name: Option<Option<String>>,
    pub checkout: ProjectCheckoutLitePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProjectCheckoutLitePayload {
    Option(Box<ProjectCheckoutLitePayloadOption>),
    Option_(Box<ProjectCheckoutLitePayloadOption2>),
    Option__(Box<ProjectCheckoutLitePayloadOption3>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceUpdateMessage {
    pub r#type: WorkspaceUpdateMessageType,
    pub payload: WorkspaceUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptPayload {
    #[serde(rename = "scriptName")]
    pub script_name: String,
    /// Paseo reads a missing value as `"service"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<WorkspaceScriptPayloadType>,
    pub hostname: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub port: Option<i64>,
    #[serde(
        rename = "localProxyUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub local_proxy_url: Option<Option<String>>,
    #[serde(
        rename = "publicProxyUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub public_proxy_url: Option<Option<String>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "proxyUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub proxy_url: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub tunnel: Option<Option<WorkspaceScriptTunnel>>,
    pub lifecycle: WorkspaceScriptLifecycle,
    #[serde(deserialize_with = "crate::wire::required")]
    pub health: Option<WorkspaceScriptHealth>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "exitCode",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub exit_code: Option<Option<Number>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "terminalId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub terminal_id: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptTunnel {
    #[serde(rename = "exposureId")]
    pub exposure_id: String,
    #[serde(rename = "providerId")]
    pub provider_id: String,
    pub state: TunnelExposureState,
    #[serde(deserialize_with = "crate::wire::required")]
    pub url: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub stability: Option<TunnelStability>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub detail: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceScriptLifecycle {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "stopped")]
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceScriptHealth {
    #[serde(rename = "healthy")]
    Healthy,
    #[serde(rename = "unhealthy")]
    Unhealthy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeWeb {
    pub host: String,
    #[serde(
        rename = "referenceRepository",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub reference_repository: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceProjectDescriptorPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(
        rename = "projectKey",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_key: Option<String>,
    #[serde(rename = "projectDisplayName")]
    pub project_display_name: String,
    #[serde(
        rename = "projectCustomName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub project_custom_name: Option<Option<String>>,
    #[serde(
        rename = "projectCustomIconRevision",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub project_custom_icon_revision: Option<Option<String>>,
    #[serde(
        rename = "projectIconRevision",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_icon_revision: Option<String>,
    #[serde(rename = "projectRootPath")]
    pub project_root_path: String,
    #[serde(rename = "projectKind")]
    pub project_kind: WorkspaceProjectDescriptorPayloadProjectKind,
    #[serde(rename = "syncSeq", default, skip_serializing_if = "Option::is_none")]
    pub sync_seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListResponse {
    pub r#type: WorkspaceLabelListResponseType,
    pub payload: WorkspaceLabelListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelUpdate {
    pub r#type: WorkspaceLabelUpdateType,
    pub payload: WorkspaceLabelUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelAssignmentSetResponse {
    pub r#type: WorkspaceLabelAssignmentSetResponseType,
    pub payload: WorkspaceLabelAssignmentSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelUpdateResponse {
    pub r#type: WorkspaceLabelUpdateResponseType,
    pub payload: WorkspaceLabelUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDeleteResponse {
    pub r#type: WorkspaceLabelDeleteResponseType,
    pub payload: WorkspaceLabelDeleteResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDeleteInspectResponse {
    pub r#type: WorkspaceLabelDeleteInspectResponseType,
    pub payload: WorkspaceLabelDeleteInspectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectUpdateMessage {
    pub r#type: ProjectUpdateMessageType,
    pub payload: ProjectUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectListResponseMessage {
    pub r#type: ProjectListResponseMessageType,
    pub payload: ProjectListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSuggestionsResponse {
    pub r#type: ProjectSuggestionsResponseType,
    pub payload: ProjectSuggestionsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSuggestion {
    #[serde(rename = "rootPath")]
    pub root_path: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "sessionCount")]
    pub session_count: i64,
    #[serde(rename = "providerIds")]
    pub provider_ids: Vec<String>,
    #[serde(rename = "lastActivityAt")]
    pub last_activity_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptStatusUpdateMessage {
    pub r#type: ScriptStatusUpdateMessageType,
    pub payload: ScriptStatusUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupProgressMessage {
    pub r#type: WorkspaceSetupProgressMessageType,
    pub payload: WorkspaceSetupProgressMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupStatusResponseMessage {
    pub r#type: WorkspaceSetupStatusResponseMessageType,
    pub payload: WorkspaceSetupStatusResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSnapshot {
    pub status: WorkspaceSetupSnapshotStatus,
    pub detail: WorkspaceSetupSnapshotDetail,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "blockedSource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub blocked_source: Option<WorkspaceSetupSnapshotBlockedSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSubscribeResponse {
    pub r#type: WorkspaceSetupSubscribeResponseType,
    pub payload: WorkspaceSetupSubscribeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupRunResponseMessage {
    pub r#type: WorkspaceSetupRunResponseMessageType,
    pub payload: WorkspaceSetupRunResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamMessage {
    pub r#type: AgentStreamMessageType,
    pub payload: AgentStreamMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStatusMessage {
    pub r#type: AgentStatusMessageType,
    pub payload: AgentStatusMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsResponseMessage {
    pub r#type: FetchAgentsResponseMessageType,
    pub payload: FetchAgentsResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSearchMatch {
    pub field: AgentSearchMatchField,
    pub ranges: Vec<AgentSearchMatchRangesItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentSearchMatchField {
    #[serde(rename = "workspace")]
    Workspace,
    #[serde(rename = "title")]
    Title,
    #[serde(rename = "branch")]
    Branch,
    #[serde(rename = "project")]
    Project,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentHistoryResponseMessage {
    pub r#type: FetchAgentHistoryResponseMessageType,
    pub payload: FetchAgentHistoryResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchRecentProviderSessionsResponseMessage {
    pub r#type: FetchRecentProviderSessionsResponseMessageType,
    pub payload: FetchRecentProviderSessionsResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentProviderSessionDescriptorPayload {
    #[serde(rename = "providerId")]
    pub provider_id: String,
    #[serde(rename = "providerLabel")]
    pub provider_label: String,
    #[serde(rename = "providerHandleId")]
    pub provider_handle_id: String,
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    #[serde(
        rename = "firstPromptPreview",
        deserialize_with = "crate::wire::required"
    )]
    pub first_prompt_preview: Option<String>,
    #[serde(
        rename = "lastPromptPreview",
        deserialize_with = "crate::wire::required"
    )]
    pub last_prompt_preview: Option<String>,
    #[serde(rename = "lastActivityAt")]
    pub last_activity_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesResponseMessage {
    pub r#type: FetchWorkspacesResponseMessageType,
    pub payload: FetchWorkspacesResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspaceResponseMessage {
    pub r#type: FetchWorkspaceResponseMessageType,
    pub payload: FetchWorkspaceResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectAddResponse {
    pub r#type: ProjectAddResponseType,
    pub payload: ProjectAddResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCreateDirectoryResponse {
    pub r#type: ProjectCreateDirectoryResponseType,
    pub payload: ProjectCreateDirectoryResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenProjectResponseMessage {
    pub r#type: OpenProjectResponseMessageType,
    pub payload: OpenProjectResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceGithubSearchRepositoriesResponse {
    pub r#type: WorkspaceGithubSearchRepositoriesResponseType,
    pub payload: WorkspaceGithubSearchRepositoriesResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GithubRepository {
    pub id: String,
    pub name: String,
    #[serde(rename = "nameWithOwner")]
    pub name_with_owner: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub description: Option<String>,
    pub visibility: GithubRepositoryVisibility,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "cloneUrl")]
    pub clone_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectGithubCloneResponse {
    pub r#type: ProjectGithubCloneResponseType,
    pub payload: ProjectGithubCloneResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartWorkspaceScriptResponseMessage {
    pub r#type: StartWorkspaceScriptResponseMessageType,
    pub payload: StartWorkspaceScriptResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptListResponseMessage {
    pub r#type: WorkspaceScriptListResponseMessageType,
    pub payload: WorkspaceScriptListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptStartResponseMessage {
    pub r#type: WorkspaceScriptStartResponseMessageType,
    pub payload: WorkspaceScriptListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptStopResponseMessage {
    pub r#type: WorkspaceScriptStopResponseMessageType,
    pub payload: WorkspaceScriptListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptTunnelOpenResponseMessage {
    pub r#type: WorkspaceScriptTunnelOpenResponseMessageType,
    pub payload: WorkspaceScriptListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptTunnelCloseResponseMessage {
    pub r#type: WorkspaceScriptTunnelCloseResponseMessageType,
    pub payload: WorkspaceScriptListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyListAvailableEditorsResponseMessage {
    pub r#type: LegacyListAvailableEditorsResponseMessageType,
    pub payload: LegacyListAvailableEditorsResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyOpenInEditorResponseMessage {
    pub r#type: LegacyOpenInEditorResponseMessageType,
    pub payload: LegacyOpenInEditorResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveWorkspaceResponseMessage {
    pub r#type: ArchiveWorkspaceResponseMessageType,
    pub payload: ArchiveWorkspaceResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveWarning {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<IndexMap<String, WorkspaceArchiveWarningParamsValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<WorkspaceArchiveWarningPlugin>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentResponseMessage {
    pub r#type: FetchAgentResponseMessageType,
    pub payload: FetchAgentResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentTimelineResponseMessage {
    pub r#type: FetchAgentTimelineResponseMessageType,
    pub payload: FetchAgentTimelineResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineEntryPayload {
    pub provider: String,
    pub item: AgentTimelineItemPayload,
    #[serde(rename = "turnId", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub timestamp: String,
    #[serde(rename = "seqStart")]
    pub seq_start: i64,
    #[serde(rename = "seqEnd")]
    pub seq_end: i64,
    #[serde(rename = "sourceSeqRanges")]
    pub source_seq_ranges: Vec<AgentTimelineEntryPayloadSourceSeqRangesItem>,
    pub collapsed: Vec<AgentTimelineEntryPayloadCollapsedItem>,
    #[serde(
        rename = "turnMetrics",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub turn_metrics: Option<Vec<AgentMetric>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineRetirement {
    pub seq: i64,
    #[serde(rename = "retireFromSeq")]
    pub retire_from_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineReplacementMessage {
    pub r#type: AgentTimelineReplacementMessageType,
    pub payload: AgentTimelineReplacementMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineRewindMessage {
    pub r#type: AgentTimelineRewindMessageType,
    pub payload: AgentTimelineRewindMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineSearchResponseMessage {
    pub r#type: AgentTimelineSearchResponseMessageType,
    pub payload: AgentTimelineSearchResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineListPromptsResponseMessage {
    pub r#type: AgentTimelineListPromptsResponseMessageType,
    pub payload: AgentTimelineListPromptsResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentListResponseMessage {
    pub r#type: ProviderSubagentListResponseMessageType,
    pub payload: ProviderSubagentListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentDescriptorPayload {
    pub id: String,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(
        rename = "parentSubagentId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub parent_subagent_id: Option<Option<String>>,
    pub provider: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub description: Option<String>,
    pub status: ProviderSubagentDescriptorPayloadStatus,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "toolCallId", deserialize_with = "crate::wire::required")]
    pub tool_call_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub cwd: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub subtitle: Option<Option<String>>,
    #[serde(
        rename = "archivedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub archived_at: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentsArchiveResponseMessage {
    pub r#type: ProviderSubagentsArchiveResponseMessageType,
    pub payload: ProviderSubagentsArchiveResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentTimelineResponseMessage {
    pub r#type: ProviderSubagentTimelineResponseMessageType,
    pub payload: ProviderSubagentTimelineResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentUpdateMessage {
    pub r#type: ProviderSubagentUpdateMessageType,
    pub payload: ProviderSubagentUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkListResponseMessage {
    pub r#type: AgentBackgroundWorkListResponseMessageType,
    pub payload: AgentBackgroundWorkListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkItem {
    pub id: String,
    pub kind: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "canStop", default, skip_serializing_if = "Option::is_none")]
    pub can_stop: Option<bool>,
    #[serde(rename = "stopToken", default, skip_serializing_if = "Option::is_none")]
    pub stop_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkStopResponseMessage {
    pub r#type: AgentBackgroundWorkStopResponseMessageType,
    pub payload: AgentBackgroundWorkStopResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkUpdateMessage {
    pub r#type: AgentBackgroundWorkUpdateMessageType,
    pub payload: AgentBackgroundWorkUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncResponseMessage {
    pub r#type: AgentQueueSyncResponseMessageType,
    pub payload: AgentQueueSyncResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncResponseMeta {
    pub mode: SyncResponseMetaMode,
    pub epoch: String,
    #[serde(rename = "headSeq")]
    pub head_seq: i64,
    #[serde(rename = "startSeq", default, skip_serializing_if = "Option::is_none")]
    pub start_seq: Option<i64>,
    #[serde(rename = "hasOlder", default, skip_serializing_if = "Option::is_none")]
    pub has_older: Option<bool>,
    #[serde(rename = "hasNewer", default, skip_serializing_if = "Option::is_none")]
    pub has_newer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<SyncResponseMetaReason>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedAgentMessagePayload {
    pub id: String,
    pub seq: i64,
    #[serde(rename = "enqueuedAt")]
    pub enqueued_at: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AgentAttachment>>,
    pub sender: QueuedMessageSender,
    pub held: bool,
    pub state: QueuedAgentMessagePayloadState,
    #[serde(
        rename = "providerSwitch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_switch: Option<QueuedProviderSwitch>,
}

crate::wire::tagged_union! {
    pub enum QueuedMessageSender by "kind" {
        User(Box<QueuedMessageSenderUser>) = "user",
        AgentMessage(Box<QueuedMessageSenderAgentMessage>) = "agent_message",
        AgentNotification(Box<QueuedMessageSenderAgentNotification>) = "agent_notification",
        ChangeRequestUpdate(Box<QueuedMessageSenderChangeRequestUpdate>) = "change_request_update",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedProviderSwitch {
    pub provider: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "modeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub mode_id: Option<Option<String>>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionedRemoval {
    pub id: String,
    pub seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueWithdrawResponseMessage {
    pub r#type: AgentQueueWithdrawResponseMessageType,
    pub payload: AgentQueueWithdrawResponseMessagePayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentQueueMissReason {
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "already_dispatching")]
    AlreadyDispatching,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueuePromoteResponseMessage {
    pub r#type: AgentQueuePromoteResponseMessageType,
    pub payload: AgentQueuePromoteResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueUpdateMessage {
    pub r#type: AgentQueueUpdateMessageType,
    pub payload: AgentQueueUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncResponseMessage {
    pub r#type: ArchivedWorkspaceHeadSyncResponseMessageType,
    pub payload: ArchivedWorkspaceHeadSyncResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadItem {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "projectId", deserialize_with = "crate::wire::required")]
    pub project_id: Option<String>,
    #[serde(rename = "projectName", deserialize_with = "crate::wire::required")]
    pub project_name: Option<String>,
    pub name: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub branch: Option<String>,
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
    pub agents: Vec<ArchivedWorkspaceHeadItemAgentsItem>,
    pub background: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveHeadMeta {
    #[serde(rename = "hasOlder")]
    pub has_older: bool,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadUpdateMessage {
    pub r#type: ArchivedWorkspaceHeadUpdateMessageType,
    pub payload: ArchivedWorkspaceHeadUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncResponseMessage {
    pub r#type: ArchivedAgentHeadSyncResponseMessageType,
    pub payload: ArchivedAgentHeadSyncResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadItem {
    pub id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    pub provider: String,
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadUpdateMessage {
    pub r#type: ArchivedAgentHeadUpdateMessageType,
    pub payload: ArchivedAgentHeadUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentTimelineSubscriptionResponseMessage {
    pub r#type: SetAgentTimelineSubscriptionResponseMessageType,
    pub payload: SetAgentTimelineSubscriptionResponseMessagePayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimelineFreshness {
    #[serde(rename = "current")]
    Current,
    #[serde(rename = "behind")]
    Behind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentAttentionRequiredMessage {
    pub r#type: AgentAttentionRequiredMessageType,
    pub payload: AgentAttentionRequiredMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentForkContextResponseMessage {
    pub r#type: AgentForkContextResponseMessageType,
    pub payload: AgentForkContextResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelAgentResponseMessage {
    pub r#type: CancelAgentResponseMessageType,
    pub payload: CancelAgentResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClearAgentAttentionResponseMessage {
    pub r#type: ClearAgentAttentionResponseMessageType,
    pub payload: ClearAgentAttentionResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreateResponse {
    pub r#type: WorkspaceCreateResponseType,
    pub payload: WorkspaceCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshot {
    pub kind: CreationSnapshotKind,
    #[serde(rename = "idempotencyKey")]
    pub idempotency_key: String,
    pub revision: i64,
    pub phase: CreationSnapshotPhase,
    #[serde(rename = "workspaceId", deserialize_with = "crate::wire::required")]
    pub workspace_id: Option<String>,
    #[serde(rename = "agentId", deserialize_with = "crate::wire::required")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<CreationSnapshotWorkspace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "setupSkippedReason",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub setup_skipped_reason: Option<String>,
    #[serde(rename = "errorCode", default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(
        rename = "failedStage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub failed_stage: Option<CreationSnapshotFailedStage>,
    #[serde(
        rename = "outcomeUnknown",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub outcome_unknown: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentCreateResponse {
    pub r#type: AgentCreateResponseType,
    pub payload: AgentCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreationUpdate {
    pub r#type: WorkspaceCreationUpdateType,
    pub payload: WorkspaceCreationUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentCreationUpdate {
    pub r#type: AgentCreationUpdateType,
    pub payload: WorkspaceCreationUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSubscribeResponse {
    pub r#type: CreationSubscribeResponseType,
    pub payload: CreationSubscribeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceClearAttentionResponse {
    pub r#type: WorkspaceClearAttentionResponseType,
    pub payload: WorkspaceClearAttentionResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMarkUnreadResponse {
    pub r#type: WorkspaceMarkUnreadResponseType,
    pub payload: WorkspaceMarkUnreadResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendAgentMessageResponseMessage {
    pub r#type: SendAgentMessageResponseMessageType,
    pub payload: SendAgentMessageResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentProviderSwitchResponseMessage {
    pub r#type: AgentProviderSwitchResponseMessageType,
    pub payload: AgentProviderSwitchResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetVoiceModeResponseMessage {
    pub r#type: SetVoiceModeResponseMessageType,
    pub payload: SetVoiceModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponse {
    pub r#type: DaemonGetStatusResponseType,
    pub payload: DaemonGetStatusResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonTailscaleSetResponse {
    pub r#type: DaemonTailscaleSetResponseType,
    pub payload: DaemonTailscaleSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetPairingOfferResponse {
    pub r#type: DaemonGetPairingOfferResponseType,
    pub payload: DaemonGetPairingOfferResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonConfigReloadResponse {
    pub r#type: DaemonConfigReloadResponseType,
    pub payload: DaemonConfigReloadResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonAuthPasswordSetResponse {
    pub r#type: DaemonAuthPasswordSetResponseType,
    pub payload: DaemonAuthPasswordSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonConnectResponse {
    pub r#type: HubManagementDaemonConnectResponseType,
    pub payload: HubManagementDaemonConnectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubRelationshipStatus {
    pub state: HubRelationshipStatusState,
    #[serde(rename = "daemonId", deserialize_with = "crate::wire::required")]
    pub daemon_id: Option<String>,
    #[serde(rename = "hubOrigin", deserialize_with = "crate::wire::required")]
    pub hub_origin: Option<String>,
    pub permissions: Vec<DaemonPermission>,
    #[serde(rename = "connectedAt", deserialize_with = "crate::wire::required")]
    pub connected_at: Option<String>,
    #[serde(rename = "lastError", deserialize_with = "crate::wire::required")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonGetStatusResponse {
    pub r#type: HubManagementDaemonGetStatusResponseType,
    pub payload: HubManagementDaemonGetStatusResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonDisconnectResponse {
    pub r#type: HubManagementDaemonDisconnectResponseType,
    pub payload: HubManagementDaemonDisconnectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonPermissionsUpdateResponse {
    pub r#type: HubManagementDaemonPermissionsUpdateResponseType,
    pub payload: HubManagementDaemonPermissionsUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticsResponse {
    pub r#type: DiagnosticsResponseType,
    pub payload: DiagnosticsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetDaemonConfigResponseMessage {
    pub r#type: GetDaemonConfigResponseMessageType,
    pub payload: GetDaemonConfigResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<MutableDaemonConfigRelay>,
    pub mcp: MutableDaemonConfigMcp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<MutableDaemonToolsConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostnames: Option<MutableDaemonConfigHostnames>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cors: Option<MutableDaemonConfigCors>,
    #[serde(
        rename = "trustedProxies",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub trusted_proxies: Option<MutableDaemonConfigTrustedProxies>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<MutableDaemonConfigGit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<MutableDaemonConfigApp>,
    #[serde(
        rename = "catalogRefreshTimeoutMs",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub catalog_refresh_timeout_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<MutableDaemonConfigUsage>,
    /// Paseo reads a missing value as `{"enabled":false}`.
    #[serde(
        rename = "browserTools",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub browser_tools: Option<MutableDaemonConfigBrowserTools>,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<IndexMap<String, MutableDaemonConfigProvidersValue>>,
    /// Paseo reads a missing value as `{"providers":[]}`.
    #[serde(
        rename = "metadataGeneration",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub metadata_generation: Option<MutableDaemonConfigMetadataGeneration>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "autoArchiveAfterMerge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_archive_after_merge: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "enableTerminalAgentHooks",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub enable_terminal_agent_hooks: Option<bool>,
    #[serde(
        rename = "idleRuntimeCleanup",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub idle_runtime_cleanup: Option<bool>,
    #[serde(
        rename = "resumeOnStartup",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub resume_on_startup: Option<bool>,
    #[serde(
        rename = "resumePrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub resume_prompt: Option<String>,
    /// Paseo reads a missing value as `""`.
    #[serde(
        rename = "appendSystemPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub append_system_prompt: Option<String>,
    #[serde(
        rename = "terminalProfiles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminal_profiles: Option<Vec<TerminalProfile>>,
    #[serde(
        rename = "agentProfiles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_profiles: Option<Vec<AgentProfile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<MutableDaemonConfigSkills>,
    #[serde(
        rename = "pluginsEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub plugins_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<IndexMap<String, PluginSource>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<SpeechSettings>,
    #[serde(
        rename = "envOverrides",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub env_overrides: Option<IndexMap<String, String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonToolsConfig {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<MutableDaemonToolGroups>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettings {
    pub dictation: SpeechSettingsDictation,
    #[serde(rename = "voiceMode")]
    pub voice_mode: SpeechSettingsVoiceMode,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpeechSttSettings {
    Local(Box<SpeechSttSettingsLocal>),
    Openai(Box<SpeechSttSettingsOpenai>),
    Option(Box<SpeechSttSettingsOption>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpeechTtsSettings {
    Local(Box<SpeechTtsSettingsLocal>),
    Openai(Box<SpeechTtsSettingsOpenai>),
    Option(Box<SpeechTtsSettingsOption>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetDaemonConfigResponseMessage {
    pub r#type: SetDaemonConfigResponseMessageType,
    pub payload: SetDaemonConfigResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadProjectConfigResponseMessage {
    pub r#type: ReadProjectConfigResponseMessageType,
    pub payload: ReadProjectConfigResponseMessagePayload,
}

crate::wire::tagged_union! {
    pub enum ProjectConfigRpcError by "code" {
        ProjectNotFound(Box<ProjectConfigRpcErrorProjectNotFound>) = "project_not_found",
        InvalidProjectConfig(Box<ProjectConfigRpcErrorInvalidProjectConfig>) = "invalid_project_config",
        StaleProjectConfig(Box<ProjectConfigRpcErrorStaleProjectConfig>) = "stale_project_config",
        WriteFailed(Box<ProjectConfigRpcErrorWriteFailed>) = "write_failed",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteProjectConfigResponseMessage {
    pub r#type: WriteProjectConfigResponseMessageType,
    pub payload: WriteProjectConfigResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModeResponseMessage {
    pub r#type: SetAgentModeResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModelResponseMessage {
    pub r#type: SetAgentModelResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentThinkingResponseMessage {
    pub r#type: SetAgentThinkingResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentFeatureResponseMessage {
    pub r#type: SetAgentFeatureResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentConfigApplyResponseMessage {
    pub r#type: AgentConfigApplyResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentDetachResponseMessage {
    pub r#type: AgentDetachResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRewindResponseMessage {
    pub r#type: AgentRewindResponseMessageType,
    pub payload: AgentRewindResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateAgentResponseMessage {
    pub r#type: UpdateAgentResponseMessageType,
    pub payload: SetAgentModeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRenameResponse {
    pub r#type: ProjectRenameResponseType,
    pub payload: ProjectRenameResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRenameResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub accepted: bool,
    #[serde(rename = "customName", deserialize_with = "crate::wire::required")]
    pub custom_name: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconSetResponse {
    pub r#type: ProjectIconSetResponseType,
    pub payload: ProjectIconSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRemoveResponse {
    pub r#type: ProjectRemoveResponseType,
    pub payload: ProjectRemoveResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRemoveResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub accepted: bool,
    /// Paseo reads a missing value as `[]`.
    #[serde(
        rename = "removedWorkspaceIds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_workspace_ids: Option<Vec<String>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Vec<ProjectRemoveBlockedWorkspace>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRemoveBlockedWorkspace {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub warnings: Vec<WorkspaceArchiveWarning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTitleSetResponse {
    pub r#type: WorkspaceTitleSetResponseType,
    pub payload: WorkspaceTitleSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTitleSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMetadataUpdateResponse {
    pub r#type: AgentMetadataUpdateResponseType,
    pub payload: AgentMetadataUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMetadataUpdateResponse {
    pub r#type: WorkspaceMetadataUpdateResponseType,
    pub payload: WorkspaceMetadataUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePinSetResponse {
    pub r#type: WorkspacePinSetResponseType,
    pub payload: WorkspacePinSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePinSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub accepted: bool,
    #[serde(rename = "pinnedAt", deserialize_with = "crate::wire::required")]
    pub pinned_at: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceBaseBranchSetResponse {
    pub r#type: WorkspaceBaseBranchSetResponseType,
    pub payload: WorkspaceBaseBranchSetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryInspectResponse {
    pub r#type: WorkspaceRecoveryInspectResponseType,
    pub payload: WorkspaceRecoveryInspectResponsePayload,
}

crate::wire::tagged_union! {
    pub enum WorkspaceRecoveryState by "kind" {
        Recoverable(Box<WorkspaceRecoveryStateRecoverable>) = "recoverable",
        Unavailable(Box<WorkspaceRecoveryStateUnavailable>) = "unavailable",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryRestoreResponse {
    pub r#type: WorkspaceRecoveryRestoreResponseType,
    pub payload: WorkspaceRecoveryRestoreResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveListResponse {
    pub r#type: WorkspaceArchiveListResponseType,
    pub payload: WorkspaceArchiveListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspacePayload {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "projectId", deserialize_with = "crate::wire::required")]
    pub project_id: Option<String>,
    #[serde(rename = "projectName", deserialize_with = "crate::wire::required")]
    pub project_name: Option<String>,
    pub name: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub branch: Option<String>,
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
    pub agents: Vec<ArchivedWorkspaceHeadItemAgentsItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveUndoResponse {
    pub r#type: WorkspaceArchiveUndoResponseType,
    pub payload: WorkspaceArchiveUndoResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveInspectResponse {
    pub r#type: WorkspaceArchiveInspectResponseType,
    pub payload: WorkspaceArchiveInspectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaitForFinishResponseMessage {
    pub r#type: WaitForFinishResponseMessageType,
    pub payload: WaitForFinishResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestMessage {
    pub r#type: AgentPermissionRequestMessageType,
    pub payload: AgentPermissionRequestMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionResolvedMessage {
    pub r#type: AgentPermissionResolvedMessageType,
    pub payload: AgentPermissionResolvedMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentDeletedMessage {
    pub r#type: AgentDeletedMessageType,
    pub payload: AgentDeletedMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentArchivedMessage {
    pub r#type: AgentArchivedMessageType,
    pub payload: AgentArchivedMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUnarchiveResponseMessage {
    pub r#type: AgentUnarchiveResponseMessageType,
    pub payload: AgentUnarchiveResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloseItemsResponse {
    pub r#type: CloseItemsResponseType,
    pub payload: CloseItemsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffSubscribeResponse {
    pub r#type: DiffSubscribeResponseType,
    pub payload: DiffSubscribeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffError {
    pub code: DiffErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusResponse {
    pub r#type: CheckoutStatusResponseType,
    pub payload: CheckoutStatusResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusUpdate {
    pub r#type: CheckoutStatusUpdateType,
    pub payload: CheckoutStatusUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatus {
    /// Paseo reads a missing value as `"github"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    #[serde(
        rename = "projectPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<Number>,
    pub url: String,
    pub title: String,
    pub state: String,
    #[serde(rename = "baseRefName")]
    pub base_ref_name: String,
    #[serde(rename = "headRefName")]
    pub head_ref_name: String,
    #[serde(rename = "isMerged")]
    pub is_merged: bool,
    /// Paseo reads a missing value as `false`.
    #[serde(rename = "isDraft", default, skip_serializing_if = "Option::is_none")]
    pub is_draft: Option<bool>,
    /// Paseo reads a missing value as `"UNKNOWN"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<CheckoutPrStatusMergeable>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<CheckoutPrStatusChecksItem>>,
    #[serde(
        rename = "checksStatus",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub checks_status: Option<String>,
    #[serde(
        rename = "reviewDecision",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub review_decision: Option<Option<String>>,
    #[serde(rename = "repoOwner", default, skip_serializing_if = "Option::is_none")]
    pub repo_owner: Option<String>,
    #[serde(rename = "repoName", default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<CheckoutPrStatusGithub>,
    #[serde(
        rename = "forgeSpecific",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub forge_specific: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponse {
    pub r#type: CheckoutDiffGetResponseType,
    pub payload: CheckoutDiffGetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeCheckoutDiffResponse {
    pub r#type: SubscribeCheckoutDiffResponseType,
    pub payload: SubscribeCheckoutDiffResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffUpdate {
    pub r#type: CheckoutDiffUpdateType,
    pub payload: CheckoutDiffUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitResponse {
    pub r#type: CheckoutCommitResponseType,
    pub payload: CheckoutCommitResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutMergeResponse {
    pub r#type: CheckoutMergeResponseType,
    pub payload: CheckoutMergeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutMergeFromBaseResponse {
    pub r#type: CheckoutMergeFromBaseResponseType,
    pub payload: CheckoutMergeFromBaseResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPullResponse {
    pub r#type: CheckoutPullResponseType,
    pub payload: CheckoutPullResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPushResponse {
    pub r#type: CheckoutPushResponseType,
    pub payload: CheckoutPushResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRefreshResponse {
    pub r#type: CheckoutRefreshResponseType,
    pub payload: CheckoutRefreshResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiscardChangesResponse {
    pub r#type: CheckoutDiscardChangesResponseType,
    pub payload: CheckoutDiscardChangesResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrCreateResponse {
    pub r#type: CheckoutPrCreateResponseType,
    pub payload: CheckoutPrCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrMergeResponse {
    pub r#type: CheckoutPrMergeResponseType,
    pub payload: CheckoutPrMergeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutForgeSetAutoMergeResponse {
    pub r#type: CheckoutForgeSetAutoMergeResponseType,
    pub payload: CheckoutForgeSetAutoMergeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutGithubSetAutoMergeResponse {
    pub r#type: CheckoutGithubSetAutoMergeResponseType,
    pub payload: CheckoutGithubSetAutoMergeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitsListResponse {
    pub r#type: CheckoutCommitsListResponseType,
    pub payload: CheckoutCommitsListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutWorktreesListResponse {
    pub r#type: CheckoutWorktreesListResponseType,
    pub payload: CheckoutWorktreesListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutWorktree {
    pub path: String,
    #[serde(rename = "branchName", deserialize_with = "crate::wire::required")]
    pub branch_name: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub head: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "containsCwd")]
    pub contains_cwd: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitFileDiffResponse {
    pub r#type: CheckoutCommitFileDiffResponseType,
    pub payload: CheckoutCommitFileDiffResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutForgeGetCheckDetailsResponse {
    pub r#type: CheckoutForgeGetCheckDetailsResponseType,
    pub payload: CheckoutForgeGetCheckDetailsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetails {
    #[serde(rename = "checkRunId")]
    pub check_run_id: Number,
    #[serde(
        rename = "workflowRunId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub workflow_run_id: Option<Option<Number>>,
    pub name: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub status: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub conclusion: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub url: Option<Option<String>>,
    #[serde(
        rename = "detailsUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub details_url: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub output: Option<Option<CheckoutCheckDetailsOutput>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Vec<CheckoutCheckDetailsAnnotationsItem>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(
        rename = "failedJobs",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub failed_jobs: Option<Vec<CheckoutCheckDetailsFailedJobsItem>>,
    /// Paseo reads a missing value as `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pipeline: Option<Option<CheckoutCheckDetailsPipeline>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutGithubGetCheckDetailsResponse {
    pub r#type: CheckoutGithubGetCheckDetailsResponseType,
    pub payload: CheckoutGithubGetCheckDetailsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusResponse {
    pub r#type: CheckoutPrStatusResponseType,
    pub payload: CheckoutPrStatusResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponse {
    pub r#type: PullRequestTimelineResponseType,
    /// Paseo reads a missing value as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<PullRequestTimelineResponsePayload>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutSwitchBranchResponse {
    pub r#type: CheckoutSwitchBranchResponseType,
    pub payload: CheckoutSwitchBranchResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRenameBranchResponse {
    pub r#type: CheckoutRenameBranchResponseType,
    pub payload: CheckoutRenameBranchResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashSaveResponse {
    pub r#type: StashSaveResponseType,
    pub payload: StashSaveResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashPopResponse {
    pub r#type: StashPopResponseType,
    pub payload: StashPopResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashListResponse {
    pub r#type: StashListResponseType,
    pub payload: StashListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidateBranchResponse {
    pub r#type: ValidateBranchResponseType,
    pub payload: ValidateBranchResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchSuggestionsResponse {
    pub r#type: BranchSuggestionsResponseType,
    pub payload: BranchSuggestionsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeSearchResponse {
    pub r#type: ForgeSearchResponseType,
    pub payload: ForgeSearchResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitHubSearchResponse {
    pub r#type: GitHubSearchResponseType,
    pub payload: GitHubSearchResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectorySuggestionsResponse {
    pub r#type: DirectorySuggestionsResponseType,
    pub payload: DirectorySuggestionsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeListResponse {
    pub r#type: PaseoWorktreeListResponseType,
    pub payload: PaseoWorktreeListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeArchiveResponse {
    pub r#type: PaseoWorktreeArchiveResponseType,
    pub payload: PaseoWorktreeArchiveResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreatePaseoWorktreeResponse {
    pub r#type: CreatePaseoWorktreeResponseType,
    pub payload: CreatePaseoWorktreeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileExplorerResponse {
    pub r#type: FileExplorerResponseType,
    pub payload: FileExplorerResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileSubscribeResponse {
    pub r#type: FileSubscribeResponseType,
    pub payload: FileSubscribeResponsePayload,
}

crate::wire::tagged_union! {
    pub enum FileVersion by "status" {
        Ready(Box<FileVersionReady>) = "ready",
        Missing(Box<FileVersionMissing>) = "missing",
        Error(Box<FileVersionError>) = "error",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUnsubscribeResponse {
    pub r#type: FileUnsubscribeResponseType,
    pub payload: FileUnsubscribeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileWriteResponse {
    pub r#type: FileWriteResponseType,
    pub payload: FileWriteResponsePayload,
}

crate::wire::tagged_union! {
    pub enum FileWriteResult by "status" {
        Written(Box<FileWriteResultWritten>) = "written",
        Conflict(Box<FileWriteResultConflict>) = "conflict",
        Error(Box<FileWriteResultError>) = "error",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryCreateResponse {
    pub r#type: FileEntryCreateResponseType,
    pub payload: FileEntryCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryRenameResponse {
    pub r#type: FileEntryRenameResponseType,
    pub payload: FileEntryRenameResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryDuplicateResponse {
    pub r#type: FileEntryDuplicateResponseType,
    pub payload: FileEntryDuplicateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryDeleteResponse {
    pub r#type: FileEntryDeleteResponseType,
    pub payload: FileEntryDeleteResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUpdate {
    pub r#type: FileUpdateType,
    pub payload: FileUpdatePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconResponse {
    pub r#type: ProjectIconResponseType,
    pub payload: ProjectIconResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconGetResponse {
    pub r#type: ProjectIconGetResponseType,
    pub payload: ProjectIconGetResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDownloadTokenResponse {
    pub r#type: FileDownloadTokenResponseType,
    pub payload: FileDownloadTokenResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUploadResponse {
    pub r#type: FileUploadResponseType,
    pub payload: FileUploadResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderModelsResponseMessage {
    pub r#type: ListProviderModelsResponseMessageType,
    pub payload: ListProviderModelsResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderModesResponseMessage {
    pub r#type: ListProviderModesResponseMessageType,
    pub payload: ListProviderModesResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderFeaturesResponseMessage {
    pub r#type: ListProviderFeaturesResponseMessageType,
    pub payload: ListProviderFeaturesResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderControlsListResponseMessage {
    pub r#type: ProviderControlsListResponseMessageType,
    pub payload: ProviderControlsListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListAvailableProvidersResponse {
    pub r#type: ListAvailableProvidersResponseType,
    pub payload: ListAvailableProvidersResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetProvidersSnapshotResponseMessage {
    pub r#type: GetProvidersSnapshotResponseMessageType,
    pub payload: GetProvidersSnapshotResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSnapshotEntry {
    pub provider: String,
    pub status: ProviderSnapshotEntryStatus,
    /// Paseo reads a missing value as `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ProviderSnapshotEntrySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ProviderSnapshotEntryModelsItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<AgentMode>>,
    #[serde(rename = "fetchedAt", default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "iconSvg", default, skip_serializing_if = "Option::is_none")]
    pub icon_svg: Option<String>,
    #[serde(rename = "docsUrl", default, skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    #[serde(
        rename = "defaultModeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub default_mode_id: Option<Option<String>>,
    #[serde(
        rename = "launchWrap",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub launch_wrap: Option<bool>,
    #[serde(
        rename = "shownModels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub shown_models: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactProviderSnapshot {
    pub entries: Vec<CompactProviderSnapshotEntry>,
    #[serde(rename = "thinkingSets")]
    pub thinking_sets: Vec<ProviderSnapshotThinkingSet>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactProviderSnapshotEntry {
    pub provider: String,
    pub status: ProviderSnapshotEntryStatus,
    /// Paseo reads a missing value as `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ProviderSnapshotEntrySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<AgentMode>>,
    #[serde(rename = "fetchedAt", default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "iconSvg", default, skip_serializing_if = "Option::is_none")]
    pub icon_svg: Option<String>,
    #[serde(rename = "docsUrl", default, skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    #[serde(
        rename = "defaultModeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub default_mode_id: Option<Option<String>>,
    #[serde(
        rename = "launchWrap",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub launch_wrap: Option<bool>,
    #[serde(
        rename = "shownModels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub shown_models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<CompactProviderSnapshotModel>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactProviderSnapshotModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(
        rename = "isSelectable",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_selectable: Option<bool>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "isDefault", default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "contextWindowMaxTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub context_window_max_tokens: Option<Number>,
    #[serde(
        rename = "defaultThinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_thinking_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy: Option<bool>,
    #[serde(
        rename = "thinkingSet",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_set: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSnapshotThinkingSet {
    pub options: Vec<AgentFeatureSelectOptionsItem>,
    #[serde(
        rename = "defaultOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_option_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProvidersSnapshotUpdateMessage {
    pub r#type: ProvidersSnapshotUpdateMessageType,
    pub payload: ProvidersSnapshotUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefreshProvidersSnapshotResponseMessage {
    pub r#type: RefreshProvidersSnapshotResponseMessageType,
    pub payload: RefreshProvidersSnapshotResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderDiagnosticResponseMessage {
    pub r#type: ProviderDiagnosticResponseMessageType,
    pub payload: ProviderDiagnosticResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationInspectResponseMessage {
    pub r#type: ProviderInstallationInspectResponseMessageType,
    pub payload: ProviderInstallationInspectResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallation {
    #[serde(
        rename = "installUrl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub install_url: Option<String>,
    #[serde(rename = "updateUrl", default, skip_serializing_if = "Option::is_none")]
    pub update_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspection: Option<ProviderInstallationInspection>,
    #[serde(rename = "canUpdate", default, skip_serializing_if = "Option::is_none")]
    pub can_update: Option<bool>,
}

crate::wire::tagged_union! {
    pub enum ProviderInstallationInspection by "status" {
        Installed(Box<ProviderInstallationInspectionInstalled>) = "installed",
        NotInstalled(Box<ProviderInstallationInspectionNotInstalled>) = "not_installed",
        Error(Box<ProviderInstallationInspectionError>) = "error",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationCheckUpdatesResponseMessage {
    pub r#type: ProviderInstallationCheckUpdatesResponseMessageType,
    pub payload: ProviderInstallationCheckUpdatesResponseMessagePayload,
}

crate::wire::tagged_union! {
    pub enum ProviderInstallationUpdateCheck by "status" {
        Current(Box<ProviderInstallationUpdateCheckCurrent>) = "current",
        Available(Box<ProviderInstallationUpdateCheckAvailable>) = "available",
        Unknown(Box<ProviderInstallationUpdateCheckUnknown>) = "unknown",
        Error(Box<ProviderInstallationUpdateCheckError>) = "error",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateResponseMessage {
    pub r#type: ProviderInstallationUpdateResponseMessageType,
    pub payload: ProviderInstallationUpdateResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdate {
    pub operation: ProviderInstallationUpdateOperation,
    pub output: Vec<ProviderInstallationUpdateOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

crate::wire::tagged_union! {
    pub enum ProviderInstallationUpdateOperation by "status" {
        Running(Box<ProviderInstallationUpdateOperationRunning>) = "running",
        Succeeded(Box<ProviderInstallationUpdateOperationSucceeded>) = "succeeded",
        Failed(Box<ProviderInstallationUpdateOperationFailed>) = "failed",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateOutput {
    pub r#type: ProviderInstallationUpdateOutputType,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateSubscribeResponseMessage {
    pub r#type: ProviderInstallationUpdateSubscribeResponseMessageType,
    pub payload: ProviderInstallationUpdateSubscribeResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateProgressMessage {
    pub r#type: ProviderInstallationUpdateProgressMessageType,
    pub payload: ProviderInstallationUpdateProgressMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateClearedMessage {
    pub r#type: ProviderInstallationUpdateClearedMessageType,
    pub payload: ProviderInstallationUpdateClearedMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageListResponseMessage {
    pub r#type: ProviderUsageListResponseMessageType,
    pub payload: ProviderUsageListResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsage {
    #[serde(rename = "providerId")]
    pub provider_id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    pub status: ProviderUsageStatus,
    #[serde(rename = "planLabel", deserialize_with = "crate::wire::required")]
    pub plan_label: Option<String>,
    #[serde(
        rename = "sourceLabel",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub source_label: Option<Option<String>>,
    #[serde(
        rename = "fetchedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub fetched_at: Option<Option<String>>,
    #[serde(
        rename = "nextRefreshAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub next_refresh_at: Option<Option<String>>,
    pub windows: Vec<ProviderUsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balances: Option<Vec<ProviderUsageBalance>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<ProviderUsageDetail>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderUsageStatus {
    #[serde(rename = "available")]
    Available,
    #[serde(rename = "unavailable")]
    Unavailable,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageWindow {
    pub id: String,
    pub label: String,
    #[serde(
        rename = "shortLabel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub short_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<bool>,
    #[serde(
        rename = "usedPct",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub used_pct: Option<Option<Number>>,
    #[serde(
        rename = "remainingPct",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub remaining_pct: Option<Option<Number>>,
    #[serde(
        rename = "resetsAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub resets_at: Option<Option<String>>,
    #[serde(
        rename = "durationSeconds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_seconds: Option<Number>,
    #[serde(
        rename = "runsOutAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub runs_out_at: Option<Option<String>>,
    #[serde(
        rename = "shortfallPct",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub shortfall_pct: Option<Option<Number>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<ProviderUsageTone>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderUsageTone {
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "danger")]
    Danger,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageBalance {
    pub id: String,
    pub label: String,
    #[serde(
        rename = "shortLabel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub short_label: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub used: Option<Option<Number>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub remaining: Option<Option<Number>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub limit: Option<Option<Number>>,
    pub unit: ProviderUsageBalanceUnit,
    #[serde(
        rename = "resetsAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub resets_at: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<ProviderUsageTone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageDetail {
    pub id: String,
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<ProviderUsageTone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageListReportsUpdateMessage {
    pub r#type: UsageListReportsUpdateMessageType,
    pub payload: UsageListReportsUpdateMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntry {
    pub id: String,
    pub account: UsageReportEntryAccount,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    #[serde(rename = "sourceId")]
    pub source_id: String,
    #[serde(rename = "sourceLabel")]
    pub source_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(
        rename = "defaultEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<UsageRefresh>,
    pub report: UsageReportEntryReport,
    #[serde(
        rename = "successfulAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub successful_at: Option<String>,
    #[serde(
        rename = "refreshDeferred",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub refresh_deferred: Option<UsageReportEntryRefreshDeferred>,
    #[serde(
        rename = "lastSuccessful",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub last_successful: Option<UsageReportEntryLastSuccessful>,
    #[serde(
        rename = "loginErrors",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub login_errors: Option<Vec<UsageReportEntryLoginErrorsItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UsageRefresh {
    #[serde(rename = "automatic")]
    Automatic,
    #[serde(rename = "manual")]
    Manual,
}

crate::wire::tagged_union! {
    pub enum UsageProblem by "kind" {
        Expired(Box<UsageProblemExpired>) = "expired",
        Rejected(Box<UsageProblemRejected>) = "rejected",
        NoQuota(Box<UsageProblemNoQuota>) = "no_quota",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageListReportsResponseMessage {
    pub r#type: UsageListReportsResponseMessageType,
    pub payload: UsageListReportsResponseMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListCommandsResponse {
    pub r#type: ListCommandsResponseType,
    pub payload: ListCommandsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListTerminalsResponse {
    pub r#type: ListTerminalsResponseType,
    pub payload: ListTerminalsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalActivity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<TerminalActivityState>,
    #[serde(
        rename = "attentionReason",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub attention_reason: Option<Option<TerminalActivityAttentionReason>>,
    #[serde(rename = "changedAt")]
    pub changed_at: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalsChanged {
    pub r#type: TerminalsChangedType,
    pub payload: TerminalsChangedPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTerminalResponse {
    pub r#type: CreateTerminalResponseType,
    pub payload: CreateTerminalResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenameTerminalResponse {
    pub r#type: RenameTerminalResponseType,
    pub payload: RenameTerminalResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalResponse {
    pub r#type: SubscribeTerminalResponseType,
    pub payload: SubscribeTerminalResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KillTerminalResponse {
    pub r#type: KillTerminalResponseType,
    pub payload: KillTerminalResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureTerminalResponse {
    pub r#type: CaptureTerminalResponseType,
    pub payload: CaptureTerminalResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalStreamExit {
    pub r#type: TerminalStreamExitType,
    pub payload: TerminalStreamExitPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalAttentionRequired {
    pub r#type: TerminalAttentionRequiredType,
    pub payload: TerminalAttentionRequiredPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNotificationMessage {
    pub r#type: PluginNotificationMessageType,
    pub payload: PluginNotificationMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PluginNotificationOpenTarget {
    Option(PluginNotificationOpenTargetOption),
    Option_(Box<PluginNotificationOpenTargetOption2>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatCreateResponse {
    pub r#type: ChatCreateResponseType,
    pub payload: ChatCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRoomDetail {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub purpose: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "messageCount")]
    pub message_count: i64,
    #[serde(rename = "lastMessageAt", deserialize_with = "crate::wire::required")]
    pub last_message_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatListResponse {
    pub r#type: ChatListResponseType,
    pub payload: ChatListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatInspectResponse {
    pub r#type: ChatInspectResponseType,
    pub payload: ChatInspectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatDeleteResponse {
    pub r#type: ChatDeleteResponseType,
    pub payload: ChatDeleteResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatPostResponse {
    pub r#type: ChatPostResponseType,
    pub payload: ChatPostResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    #[serde(rename = "roomId")]
    pub room_id: String,
    #[serde(rename = "authorAgentId")]
    pub author_agent_id: String,
    pub body: String,
    #[serde(
        rename = "replyToMessageId",
        deserialize_with = "crate::wire::required"
    )]
    pub reply_to_message_id: Option<String>,
    #[serde(rename = "mentionAgentIds")]
    pub mention_agent_ids: Vec<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatReadResponse {
    pub r#type: ChatReadResponseType,
    pub payload: ChatReadResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatWaitResponse {
    pub r#type: ChatWaitResponseType,
    pub payload: ChatWaitResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCreateResponse {
    pub r#type: ScheduleCreateResponseType,
    pub payload: ScheduleCreateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleSummary {
    pub id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub name: Option<String>,
    pub prompt: String,
    pub cadence: ScheduleCadence,
    pub target: ScheduleTarget,
    pub status: ScheduleStatus,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "nextRunAt", deserialize_with = "crate::wire::required")]
    pub next_run_at: Option<String>,
    #[serde(rename = "lastRunAt", deserialize_with = "crate::wire::required")]
    pub last_run_at: Option<String>,
    #[serde(rename = "pausedAt", deserialize_with = "crate::wire::required")]
    pub paused_at: Option<String>,
    #[serde(rename = "expiresAt", deserialize_with = "crate::wire::required")]
    pub expires_at: Option<String>,
    #[serde(rename = "maxRuns", deserialize_with = "crate::wire::required")]
    pub max_runs: Option<i64>,
}

crate::wire::tagged_union! {
    pub enum ScheduleTarget by "type" {
        Agent(Box<ScheduleTargetAgent>) = "agent",
        NewAgent(Box<ScheduleTargetNewAgent>) = "new-agent",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScheduleStatus {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "completed")]
    Completed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleListResponse {
    pub r#type: ScheduleListResponseType,
    pub payload: ScheduleListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsListResponse {
    pub r#type: SpeechLocalModelsListResponseType,
    pub payload: SpeechLocalModelsListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalSpeechModel {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub description: String,
    pub languages: Vec<String>,
    #[serde(rename = "downloadSizeBytes")]
    pub download_size_bytes: Number,
    #[serde(rename = "isDefault")]
    pub is_default: bool,
    #[serde(rename = "inUse")]
    pub in_use: bool,
    pub status: String,
    #[serde(
        rename = "receivedBytes",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub received_bytes: Option<Number>,
    #[serde(
        rename = "totalBytes",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub total_bytes: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsDownloadResponse {
    pub r#type: SpeechLocalModelsDownloadResponseType,
    pub payload: SpeechLocalModelsDownloadResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsDeleteResponse {
    pub r#type: SpeechLocalModelsDeleteResponseType,
    pub payload: SpeechLocalModelsDeleteResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleInspectResponse {
    pub r#type: ScheduleInspectResponseType,
    pub payload: ScheduleInspectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredSchedule {
    pub id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub name: Option<String>,
    pub prompt: String,
    pub cadence: ScheduleCadence,
    pub target: ScheduleTarget,
    pub status: ScheduleStatus,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "nextRunAt", deserialize_with = "crate::wire::required")]
    pub next_run_at: Option<String>,
    #[serde(rename = "lastRunAt", deserialize_with = "crate::wire::required")]
    pub last_run_at: Option<String>,
    #[serde(rename = "pausedAt", deserialize_with = "crate::wire::required")]
    pub paused_at: Option<String>,
    #[serde(rename = "expiresAt", deserialize_with = "crate::wire::required")]
    pub expires_at: Option<String>,
    #[serde(rename = "maxRuns", deserialize_with = "crate::wire::required")]
    pub max_runs: Option<i64>,
    pub runs: Vec<ScheduleRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRun {
    pub id: String,
    #[serde(rename = "scheduledFor")]
    pub scheduled_for: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "endedAt", deserialize_with = "crate::wire::required")]
    pub ended_at: Option<String>,
    pub status: ScheduleRunStatus,
    #[serde(rename = "agentId", deserialize_with = "crate::wire::required")]
    pub agent_id: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub workspace_id: Option<Option<String>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub output: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleLogsResponse {
    pub r#type: ScheduleLogsResponseType,
    pub payload: ScheduleLogsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchedulePauseResponse {
    pub r#type: SchedulePauseResponseType,
    pub payload: SchedulePauseResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleResumeResponse {
    pub r#type: ScheduleResumeResponseType,
    pub payload: ScheduleResumeResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleDeleteResponse {
    pub r#type: ScheduleDeleteResponseType,
    pub payload: ScheduleDeleteResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRunOnceResponse {
    pub r#type: ScheduleRunOnceResponseType,
    pub payload: ScheduleRunOnceResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleUpdateResponse {
    pub r#type: ScheduleUpdateResponseType,
    pub payload: ScheduleUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopRunResponse {
    pub r#type: LoopRunResponseType,
    pub payload: LoopRunResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopRecord {
    pub id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub name: Option<String>,
    pub prompt: String,
    pub cwd: String,
    pub provider: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub model: Option<String>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "modeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub mode_id: Option<Option<String>>,
    #[serde(rename = "workerProvider", deserialize_with = "crate::wire::required")]
    pub worker_provider: Option<String>,
    #[serde(rename = "workerModel", deserialize_with = "crate::wire::required")]
    pub worker_model: Option<String>,
    #[serde(
        rename = "verifierProvider",
        deserialize_with = "crate::wire::required"
    )]
    pub verifier_provider: Option<String>,
    #[serde(rename = "verifierModel", deserialize_with = "crate::wire::required")]
    pub verifier_model: Option<String>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "verifierModeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub verifier_mode_id: Option<Option<String>>,
    #[serde(rename = "verifyPrompt", deserialize_with = "crate::wire::required")]
    pub verify_prompt: Option<String>,
    #[serde(rename = "verifyChecks")]
    pub verify_checks: Vec<String>,
    pub archive: bool,
    #[serde(rename = "sleepMs")]
    pub sleep_ms: i64,
    #[serde(rename = "maxIterations", deserialize_with = "crate::wire::required")]
    pub max_iterations: Option<i64>,
    #[serde(rename = "maxTimeMs", deserialize_with = "crate::wire::required")]
    pub max_time_ms: Option<i64>,
    pub status: LoopRecordStatus,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "completedAt", deserialize_with = "crate::wire::required")]
    pub completed_at: Option<String>,
    #[serde(rename = "stopRequestedAt", deserialize_with = "crate::wire::required")]
    pub stop_requested_at: Option<String>,
    pub iterations: Vec<LoopIterationRecord>,
    pub logs: Vec<LoopLogEntry>,
    #[serde(rename = "nextLogSeq")]
    pub next_log_seq: i64,
    #[serde(rename = "activeIteration", deserialize_with = "crate::wire::required")]
    pub active_iteration: Option<i64>,
    #[serde(
        rename = "activeWorkerAgentId",
        deserialize_with = "crate::wire::required"
    )]
    pub active_worker_agent_id: Option<String>,
    #[serde(
        rename = "activeVerifierAgentId",
        deserialize_with = "crate::wire::required"
    )]
    pub active_verifier_agent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopIterationRecord {
    pub index: i64,
    #[serde(rename = "workerAgentId", deserialize_with = "crate::wire::required")]
    pub worker_agent_id: Option<String>,
    #[serde(rename = "workerStartedAt")]
    pub worker_started_at: String,
    #[serde(
        rename = "workerCompletedAt",
        deserialize_with = "crate::wire::required"
    )]
    pub worker_completed_at: Option<String>,
    #[serde(rename = "verifierAgentId", deserialize_with = "crate::wire::required")]
    pub verifier_agent_id: Option<String>,
    pub status: LoopIterationRecordStatus,
    #[serde(rename = "workerOutcome", deserialize_with = "crate::wire::required")]
    pub worker_outcome: Option<LoopIterationRecordWorkerOutcome>,
    #[serde(rename = "failureReason", deserialize_with = "crate::wire::required")]
    pub failure_reason: Option<String>,
    #[serde(rename = "verifyChecks")]
    pub verify_checks: Vec<LoopVerifyCheckResult>,
    #[serde(rename = "verifyPrompt", deserialize_with = "crate::wire::required")]
    pub verify_prompt: Option<LoopVerifyPromptResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopVerifyCheckResult {
    pub command: String,
    #[serde(rename = "exitCode")]
    pub exit_code: i64,
    pub passed: bool,
    pub stdout: String,
    pub stderr: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "completedAt")]
    pub completed_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopVerifyPromptResult {
    pub passed: bool,
    pub reason: String,
    #[serde(rename = "verifierAgentId", deserialize_with = "crate::wire::required")]
    pub verifier_agent_id: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "completedAt")]
    pub completed_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopLogEntry {
    pub seq: i64,
    pub timestamp: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub iteration: Option<i64>,
    pub source: LoopLogEntrySource,
    pub level: LoopLogEntryLevel,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopListResponse {
    pub r#type: LoopListResponseType,
    pub payload: LoopListResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopListItem {
    pub id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub name: Option<String>,
    pub status: LoopListItemStatus,
    pub cwd: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    #[serde(rename = "activeIteration", deserialize_with = "crate::wire::required")]
    pub active_iteration: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopInspectResponse {
    pub r#type: LoopInspectResponseType,
    pub payload: LoopInspectResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopLogsResponse {
    pub r#type: LoopLogsResponseType,
    pub payload: LoopLogsResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopStopResponse {
    pub r#type: LoopStopResponseType,
    pub payload: LoopStopResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonUpdateProgressMessage {
    pub r#type: DaemonUpdateProgressMessageType,
    pub payload: DaemonUpdateProgressMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonUpdateResponse {
    pub r#type: DaemonUpdateResponseType,
    pub payload: DaemonUpdateResponsePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSHelloRejectedMessage {
    pub r#type: WSHelloRejectedMessageType,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

crate::wire::tagged_union! {
    pub enum TunnelReply by "type" {
        TunnelReady(Box<WSTunnelReadyMessage>) = "tunnel_ready",
        TunnelError(Box<WSTunnelErrorMessage>) = "tunnel_error",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSTunnelReadyMessage {
    pub r#type: WSTunnelReadyMessageType,
    #[serde(rename = "maxFramePayloadBytes")]
    pub max_frame_payload_bytes: i64,
    #[serde(rename = "initialStreamWindowBytes")]
    pub initial_stream_window_bytes: i64,
    #[serde(rename = "initialConnectionWindowBytes")]
    pub initial_connection_window_bytes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSTunnelErrorMessage {
    pub r#type: WSTunnelErrorMessageType,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSPingMessageType {
    #[default]
    #[serde(rename = "ping")]
    Ping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSHelloMessageType {
    #[default]
    #[serde(rename = "hello")]
    Hello,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSHelloMessageProducer {
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(rename = "sourceId")]
    pub source_id: String,
}

crate::wire::tagged_union! {
    pub enum WSHelloMessageAuth by "kind" {
        Password(Box<WSHelloMessageAuthPassword>) = "password",
        LocalCredential(Box<WSHelloMessageAuthLocalCredential>) = "localCredential",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSHelloMessageCapabilities {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hello_rejection: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evolvable_hello_rejection: Option<bool>,
    #[serde(
        rename = "pushNotifications",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub push_notifications: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_event_subscriptions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_providers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_merge_enum: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selective_agent_timeline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_mode_icons: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reflowable_snapshot: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_subagents: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_provider_snapshots: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_snapshot_references: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_replacement_invalidation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_rewind_operations: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_notifications: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_timeline_items: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_provider_switches: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_agents: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectless_workspaces: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_archive_warnings: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_host: Option<BrowserAutomationHostCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_codecs: Option<Vec<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSTunnelHelloMessageType {
    #[default]
    #[serde(rename = "tunnel_hello")]
    TunnelHello,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSRecordingStateMessageType {
    #[default]
    #[serde(rename = "recording_state")]
    RecordingState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSSessionInboundType {
    #[default]
    #[serde(rename = "session")]
    Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonClientsListRequestType {
    #[default]
    #[serde(rename = "daemon.clients.list.request")]
    DaemonClientsListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsListRequestType {
    #[default]
    #[serde(rename = "hosts.list.request")]
    HostsListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsAddRequestType {
    #[default]
    #[serde(rename = "hosts.add.request")]
    HostsAddRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsUpdateRequestType {
    #[default]
    #[serde(rename = "hosts.update.request")]
    HostsUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRemoveRequestType {
    #[default]
    #[serde(rename = "hosts.remove.request")]
    HostsRemoveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsLinkOpenRequestType {
    #[default]
    #[serde(rename = "hosts.link.open.request")]
    HostsLinkOpenRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsLinkAckType {
    #[default]
    #[serde(rename = "hosts.link.ack.request")]
    HostsLinkAckRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRouteOpenRequestType {
    #[default]
    #[serde(rename = "hosts.route.open.request")]
    HostsRouteOpenRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRouteFrameRequestType {
    #[default]
    #[serde(rename = "hosts.route.frame.request")]
    HostsRouteFrameRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRouteCloseRequestType {
    #[default]
    #[serde(rename = "hosts.route.close.request")]
    HostsRouteCloseRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelProvidersListRequestType {
    #[default]
    #[serde(rename = "tunnel.providers.list.request")]
    TunnelProvidersListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposuresListRequestType {
    #[default]
    #[serde(rename = "tunnel.exposures.list.request")]
    TunnelExposuresListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposureOpenRequestType {
    #[default]
    #[serde(rename = "tunnel.exposure.open.request")]
    TunnelExposureOpenRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposureCloseRequestType {
    #[default]
    #[serde(rename = "tunnel.exposure.close.request")]
    TunnelExposureCloseRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerGetStatusRequestType {
    #[default]
    #[serde(rename = "mcp_server.get_status.request")]
    McpServerGetStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerConfigureRequestType {
    #[default]
    #[serde(rename = "mcp_server.configure.request")]
    McpServerConfigureRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerAccessListRequestType {
    #[default]
    #[serde(rename = "mcp_server.access.list.request")]
    McpServerAccessListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerTokensCreateRequestType {
    #[default]
    #[serde(rename = "mcp_server.tokens.create.request")]
    McpServerTokensCreateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerCredentialsRevokeRequestType {
    #[default]
    #[serde(rename = "mcp_server.credentials.revoke.request")]
    McpServerCredentialsRevokeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerApprovalsDecideRequestType {
    #[default]
    #[serde(rename = "mcp_server.approvals.decide.request")]
    McpServerApprovalsDecideRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum McpServerApprovalsDecideRequestDecision {
    #[serde(rename = "approve")]
    Approve,
    #[serde(rename = "deny")]
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerApprovalCodesCreateRequestType {
    #[default]
    #[serde(rename = "mcp_server.approval_codes.create.request")]
    McpServerApprovalCodesCreateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum NetworkTunnelCreateTicketRequestType {
    #[default]
    #[serde(rename = "network.tunnel.create_ticket.request")]
    NetworkTunnelCreateTicketRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserHostRegisterRequestType {
    #[default]
    #[serde(rename = "browser.host.register.request")]
    BrowserHostRegisterRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserHostRegisterRequestSupportedCommandsItem {
    #[serde(rename = "list_tabs")]
    ListTabs,
    #[serde(rename = "new_tab")]
    NewTab,
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "click")]
    Click,
    #[serde(rename = "fill")]
    Fill,
    #[serde(rename = "wait")]
    Wait,
    #[serde(rename = "type")]
    Type,
    #[serde(rename = "keypress")]
    Keypress,
    #[serde(rename = "navigate")]
    Navigate,
    #[serde(rename = "back")]
    Back,
    #[serde(rename = "forward")]
    Forward,
    #[serde(rename = "reload")]
    Reload,
    #[serde(rename = "screenshot")]
    Screenshot,
    #[serde(rename = "upload")]
    Upload,
    #[serde(rename = "select")]
    Select,
    #[serde(rename = "hover")]
    Hover,
    #[serde(rename = "drag")]
    Drag,
    #[serde(rename = "logs")]
    Logs,
    #[serde(rename = "evaluate")]
    Evaluate,
    #[serde(rename = "scroll")]
    Scroll,
    #[serde(rename = "resize")]
    Resize,
    #[serde(rename = "close_tab")]
    CloseTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscriptionReleaseRequestType {
    #[default]
    #[serde(rename = "subscription.release.request")]
    SubscriptionReleaseRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SessionEventsSetSubscriptionRequestType {
    #[default]
    #[serde(rename = "session.events.set_subscription.request")]
    SessionEventsSetSubscriptionRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateRequestType {
    #[default]
    #[serde(rename = "hub.execution.agent.create.request")]
    HubExecutionAgentCreateRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequestToolPolicy {
    pub preapproved: Vec<HubExecutionAgentCreateRequestToolPolicyPreapprovedItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmatched: Option<HubExecutionAgentCreateRequestToolPolicyUnmatched>,
    #[serde(
        rename = "denyMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub deny_message: Option<String>,
}

crate::wire::tagged_union! {
    pub enum HubExecutionAgentCreateRequestMcpServersValue by "type" {
        Stdio(Box<HubExecutionAgentCreateRequestMcpServersValueStdio>) = "stdio",
        Http(Box<HubExecutionAgentCreateRequestMcpServersValueHttp>) = "http",
        Sse(Box<HubExecutionAgentCreateRequestMcpServersValueSse>) = "sse",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAgentWorktreeTargetBranchOff {
    pub mode: CreateAgentWorktreeTargetBranchOffMode,
    #[serde(rename = "newBranch")]
    pub new_branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAgentWorktreeTargetCheckoutBranch {
    pub mode: CreateAgentWorktreeTargetCheckoutBranchMode,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAgentWorktreeTargetCheckoutPr {
    pub mode: CreateAgentWorktreeTargetCheckoutPrMode,
    #[serde(rename = "prNumber")]
    pub pr_number: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentValidateRequestType {
    #[default]
    #[serde(rename = "hub.execution.agent.validate.request")]
    HubExecutionAgentValidateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionControlRequestType {
    #[default]
    #[serde(rename = "hub.execution.control.request")]
    HubExecutionControlRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationExecuteResponseType {
    #[default]
    #[serde(rename = "browser.automation.execute.response")]
    BrowserAutomationExecuteResponse,
}

crate::wire::tagged_union! {
    pub enum BrowserAutomationExecuteResponsePayload by "ok" {
        Ok(Box<BrowserAutomationExecuteResponsePayloadOk>) = true,
        Error(Box<BrowserAutomationExecuteResponsePayloadError>) = false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationListTabsResultCommand {
    #[default]
    #[serde(rename = "list_tabs")]
    ListTabs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationNewTabResultCommand {
    #[default]
    #[serde(rename = "new_tab")]
    NewTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationSnapshotResultCommand {
    #[default]
    #[serde(rename = "snapshot")]
    Snapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationSnapshotResultFormat {
    #[default]
    #[serde(rename = "aria-yaml")]
    AriaYaml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationClickResultCommand {
    #[default]
    #[serde(rename = "click")]
    Click,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationFillResultCommand {
    #[default]
    #[serde(rename = "fill")]
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationWaitResultCommand {
    #[default]
    #[serde(rename = "wait")]
    Wait,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserAutomationWaitResultMatched {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "url")]
    Url,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationTypeResultCommand {
    #[default]
    #[serde(rename = "type")]
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationKeypressResultCommand {
    #[default]
    #[serde(rename = "keypress")]
    Keypress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationNavigateResultCommand {
    #[default]
    #[serde(rename = "navigate")]
    Navigate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationBackResultCommand {
    #[default]
    #[serde(rename = "back")]
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationForwardResultCommand {
    #[default]
    #[serde(rename = "forward")]
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationReloadResultCommand {
    #[default]
    #[serde(rename = "reload")]
    Reload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationScreenshotResultCommand {
    #[default]
    #[serde(rename = "screenshot")]
    Screenshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationScreenshotResultMimeType {
    #[default]
    #[serde(rename = "image/png")]
    ImagePng,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationUploadResultCommand {
    #[default]
    #[serde(rename = "upload")]
    Upload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationSelectResultCommand {
    #[default]
    #[serde(rename = "select")]
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationHoverResultCommand {
    #[default]
    #[serde(rename = "hover")]
    Hover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationDragResultCommand {
    #[default]
    #[serde(rename = "drag")]
    Drag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationLogsResultCommand {
    #[default]
    #[serde(rename = "logs")]
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationEvaluateResultCommand {
    #[default]
    #[serde(rename = "evaluate")]
    Evaluate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationScrollResultCommand {
    #[default]
    #[serde(rename = "scroll")]
    Scroll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationResizeResultCommand {
    #[default]
    #[serde(rename = "resize")]
    Resize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationCloseTabResultCommand {
    #[default]
    #[serde(rename = "close_tab")]
    CloseTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserAutomationDialogEventType {
    #[serde(rename = "alert")]
    Alert,
    #[serde(rename = "confirm")]
    Confirm,
    #[serde(rename = "prompt")]
    Prompt,
    #[serde(rename = "beforeunload")]
    Beforeunload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserAutomationDialogEventAction {
    #[serde(rename = "accepted")]
    Accepted,
    #[serde(rename = "dismissed")]
    Dismissed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum VoiceAudioChunkMessageType {
    #[default]
    #[serde(rename = "voice_audio_chunk")]
    VoiceAudioChunk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AbortRequestMessageType {
    #[default]
    #[serde(rename = "abort_request")]
    AbortRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AudioPlayedMessageType {
    #[default]
    #[serde(rename = "audio_played")]
    AudioPlayed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentsRequestMessageType {
    #[default]
    #[serde(rename = "fetch_agents_request")]
    FetchAgentsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentsRequestMessageScope {
    #[default]
    #[serde(rename = "active")]
    Active,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsRequestMessageFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<IndexMap<String, String>>,
    #[serde(
        rename = "projectKeys",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub project_keys: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statuses: Option<Vec<AgentStatus>>,
    #[serde(
        rename = "includeArchived",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_archived: Option<bool>,
    #[serde(
        rename = "archivedOnly",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub archived_only: Option<bool>,
    #[serde(
        rename = "excludeSubagents",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub exclude_subagents: Option<bool>,
    #[serde(
        rename = "requiresAttention",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_attention: Option<bool>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "includeInternal",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_internal: Option<bool>,
    #[serde(
        rename = "includeBackground",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_background: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentsRequestMessageOrder {
    #[serde(rename = "updated_at")]
    UpdatedAt,
    #[serde(rename = "attention")]
    Attention,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsRequestMessageSortItem {
    pub key: FetchAgentsRequestMessageSortItemKey,
    pub direction: FetchAgentsRequestMessageSortItemDirection,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsRequestMessagePage {
    pub limit: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsRequestMessageSubscribe {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsRequestMessageSync {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(rename = "afterSeq", default, skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentHistoryRequestMessageType {
    #[default]
    #[serde(rename = "fetch_agent_history_request")]
    FetchAgentHistoryRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentHistoryRequestMessageSortItem {
    pub key: FetchAgentHistoryRequestMessageSortItemKey,
    pub direction: FetchAgentHistoryRequestMessageSortItemDirection,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentHistoryRequestMessagePage {
    pub limit: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchRecentProviderSessionsRequestMessageType {
    #[default]
    #[serde(rename = "fetch_recent_provider_sessions_request")]
    FetchRecentProviderSessionsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchWorkspacesRequestMessageType {
    #[default]
    #[serde(rename = "fetch_workspaces_request")]
    FetchWorkspacesRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesRequestMessageFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "idPrefix", default, skip_serializing_if = "Option::is_none")]
    pub id_prefix: Option<String>,
    #[serde(
        rename = "includeInternal",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_internal: Option<bool>,
    #[serde(
        rename = "includeBackground",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub include_background: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesRequestMessageSortItem {
    pub key: FetchWorkspacesRequestMessageSortItemKey,
    pub direction: FetchWorkspacesRequestMessageSortItemDirection,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesRequestMessagePage {
    pub limit: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesRequestMessageSubscribe {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchWorkspaceRequestMessageType {
    #[default]
    #[serde(rename = "fetch_workspace_request")]
    FetchWorkspaceRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectListRequestMessageType {
    #[default]
    #[serde(rename = "project.list.request")]
    ProjectListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectSuggestionsRequestType {
    #[default]
    #[serde(rename = "project.suggestions.request")]
    ProjectSuggestionsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentRequestMessageType {
    #[default]
    #[serde(rename = "fetch_agent_request")]
    FetchAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DeleteAgentRequestMessageType {
    #[default]
    #[serde(rename = "delete_agent_request")]
    DeleteAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchiveAgentRequestMessageType {
    #[default]
    #[serde(rename = "archive_agent_request")]
    ArchiveAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentUnarchiveRequestMessageType {
    #[default]
    #[serde(rename = "agent.unarchive.request")]
    AgentUnarchiveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CloseItemsRequestMessageType {
    #[default]
    #[serde(rename = "close_items_request")]
    CloseItemsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UpdateAgentRequestMessageType {
    #[default]
    #[serde(rename = "update_agent_request")]
    UpdateAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectRenameRequestType {
    #[default]
    #[serde(rename = "project.rename.request")]
    ProjectRenameRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconSetRequestType {
    #[default]
    #[serde(rename = "project.icon.set.request")]
    ProjectIconSetRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconSourceAutomatic {
    pub r#type: ProjectIconSourceAutomaticType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconSourceUpload {
    pub r#type: ProjectIconSourceUploadType,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectRemoveRequestType {
    #[default]
    #[serde(rename = "project.remove.request")]
    ProjectRemoveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceTitleSetRequestType {
    #[default]
    #[serde(rename = "workspace.title.set.request")]
    WorkspaceTitleSetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentMetadataUpdateRequestType {
    #[default]
    #[serde(rename = "agent.metadata.update.request")]
    AgentMetadataUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceMetadataUpdateRequestType {
    #[default]
    #[serde(rename = "workspace.metadata.update.request")]
    WorkspaceMetadataUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspacePinSetRequestType {
    #[default]
    #[serde(rename = "workspace.pin.set.request")]
    WorkspacePinSetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceBaseBranchSetRequestType {
    #[default]
    #[serde(rename = "workspace.base_branch.set.request")]
    WorkspaceBaseBranchSetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelListRequestType {
    #[default]
    #[serde(rename = "workspace.label.list.request")]
    WorkspaceLabelListRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListRequestSubscribe {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListRequestSync {
    pub generation: String,
    #[serde(rename = "afterSeq")]
    pub after_seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelAssignmentSetRequestType {
    #[default]
    #[serde(rename = "workspace.label.assignment.set.request")]
    WorkspaceLabelAssignmentSetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelUpdateRequestType {
    #[default]
    #[serde(rename = "workspace.label.update.request")]
    WorkspaceLabelUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelDeleteRequestType {
    #[default]
    #[serde(rename = "workspace.label.delete.request")]
    WorkspaceLabelDeleteRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelDeleteInspectRequestType {
    #[default]
    #[serde(rename = "workspace.label.delete.inspect.request")]
    WorkspaceLabelDeleteInspectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceRecoveryInspectRequestType {
    #[default]
    #[serde(rename = "workspace.recovery.inspect.request")]
    WorkspaceRecoveryInspectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceRecoveryRestoreRequestType {
    #[default]
    #[serde(rename = "workspace.recovery.restore.request")]
    WorkspaceRecoveryRestoreRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceArchiveListRequestType {
    #[default]
    #[serde(rename = "workspace.archive.list.request")]
    WorkspaceArchiveListRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveListRequestBefore {
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceArchiveUndoRequestType {
    #[default]
    #[serde(rename = "workspace.archive.undo.request")]
    WorkspaceArchiveUndoRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceArchiveInspectRequestType {
    #[default]
    #[serde(rename = "workspace.archive.inspect.request")]
    WorkspaceArchiveInspectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetVoiceModeMessageType {
    #[default]
    #[serde(rename = "set_voice_mode")]
    SetVoiceMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SendAgentMessageRequestType {
    #[default]
    #[serde(rename = "send_agent_message_request")]
    SendAgentMessageRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendAgentMessageRequestImagesItem {
    pub data: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentAttachmentText {
    pub r#type: AgentAttachmentTextType,
    #[serde(rename = "mimeType")]
    pub mime_type: AgentAttachmentTextMimeType,
    #[serde(
        rename = "contextKind",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub context_kind: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub title: Option<Option<String>>,
    pub text: String,
    #[serde(
        rename = "externalResource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub external_resource: Option<ExternalResourceAttachmentMetadata>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ForgeChangeRequestAttachmentType {
    #[default]
    #[serde(rename = "forge_change_request")]
    ForgeChangeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ForgeChangeRequestAttachmentMimeType {
    #[default]
    #[serde(rename = "application/paseo-forge-change-request")]
    ApplicationPaseoForgeChangeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ForgeIssueAttachmentType {
    #[default]
    #[serde(rename = "forge_issue")]
    ForgeIssue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ForgeIssueAttachmentMimeType {
    #[default]
    #[serde(rename = "application/paseo-forge-issue")]
    ApplicationPaseoForgeIssue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GitHubPrAttachmentType {
    #[default]
    #[serde(rename = "github_pr")]
    GithubPr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GitHubPrAttachmentMimeType {
    #[default]
    #[serde(rename = "application/github-pr")]
    ApplicationGithubPr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GitHubIssueAttachmentType {
    #[default]
    #[serde(rename = "github_issue")]
    GithubIssue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GitHubIssueAttachmentMimeType {
    #[default]
    #[serde(rename = "application/github-issue")]
    ApplicationGithubIssue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ReviewAttachmentType {
    #[default]
    #[serde(rename = "review")]
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ReviewAttachmentMimeType {
    #[default]
    #[serde(rename = "application/paseo-review")]
    ApplicationPaseoReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReviewAttachmentMode {
    #[serde(rename = "uncommitted")]
    Uncommitted,
    #[serde(rename = "base")]
    Base,
    #[serde(rename = "all")]
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReviewAttachmentCommentSide {
    #[serde(rename = "old")]
    Old,
    #[serde(rename = "new")]
    New,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewAttachmentCommentContext {
    #[serde(rename = "hunkHeader")]
    pub hunk_header: String,
    #[serde(rename = "targetLine")]
    pub target_line: ReviewAttachmentContextLine,
    pub lines: Vec<ReviewAttachmentContextLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReviewAttachmentContextLineType {
    #[serde(rename = "add")]
    Add,
    #[serde(rename = "remove")]
    Remove,
    #[serde(rename = "context")]
    Context,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UploadedFileAttachmentType {
    #[default]
    #[serde(rename = "uploaded_file")]
    UploadedFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UploadedFileAttachmentRole {
    #[default]
    #[serde(rename = "image")]
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentProviderSwitchRequestType {
    #[default]
    #[serde(rename = "agent.provider.switch.request")]
    AgentProviderSwitchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentProviderSwitchRequestActiveTurnBehavior {
    #[default]
    #[serde(rename = "queue")]
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WaitForFinishRequestType {
    #[default]
    #[serde(rename = "wait_for_finish_request")]
    WaitForFinishRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonGetStatusRequestType {
    #[default]
    #[serde(rename = "daemon.get_status.request")]
    DaemonGetStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonTailscaleSetRequestType {
    #[default]
    #[serde(rename = "daemon.tailscale.set.request")]
    DaemonTailscaleSetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonGetPairingOfferRequestType {
    #[default]
    #[serde(rename = "daemon.get_pairing_offer.request")]
    DaemonGetPairingOfferRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonConfigReloadRequestType {
    #[default]
    #[serde(rename = "daemon.config.reload.request")]
    DaemonConfigReloadRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonAuthPasswordSetRequestType {
    #[default]
    #[serde(rename = "daemon.auth.password.set.request")]
    DaemonAuthPasswordSetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonConnectRequestType {
    #[default]
    #[serde(rename = "hub.management.daemon.connect.request")]
    HubManagementDaemonConnectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonGetStatusRequestType {
    #[default]
    #[serde(rename = "hub.management.daemon.get_status.request")]
    HubManagementDaemonGetStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonDisconnectRequestType {
    #[default]
    #[serde(rename = "hub.management.daemon.disconnect.request")]
    HubManagementDaemonDisconnectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonPermissionsUpdateRequestType {
    #[default]
    #[serde(rename = "hub.management.daemon.permissions.update.request")]
    HubManagementDaemonPermissionsUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiagnosticsRequestType {
    #[default]
    #[serde(rename = "diagnostics.request")]
    DiagnosticsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginCatalogGetRequestType {
    #[default]
    #[serde(rename = "plugin.catalog.get.request")]
    PluginCatalogGetRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginCatalogGetRequestCachedClientBundlesItem {
    pub id: String,
    #[serde(rename = "clientBundleHash")]
    pub client_bundle_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginListRequestType {
    #[default]
    #[serde(rename = "plugin.list.request")]
    PluginListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginLogsGetRequestType {
    #[default]
    #[serde(rename = "plugin.logs.get.request")]
    PluginLogsGetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginDirectoryInstallRequestType {
    #[default]
    #[serde(rename = "plugin.directory.install.request")]
    PluginDirectoryInstallRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginDirectoryInspectRequestType {
    #[default]
    #[serde(rename = "plugin.directory.inspect.request")]
    PluginDirectoryInspectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceInstallRequestType {
    #[default]
    #[serde(rename = "plugin.source.install.request")]
    PluginSourceInstallRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceStatusRequestType {
    #[default]
    #[serde(rename = "plugin.source.status.request")]
    PluginSourceStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRegistryListRequestType {
    #[default]
    #[serde(rename = "plugin.registry.list.request")]
    PluginRegistryListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRegistryGetRequestType {
    #[default]
    #[serde(rename = "plugin.registry.get.request")]
    PluginRegistryGetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceUpdateRequestType {
    #[default]
    #[serde(rename = "plugin.source.update.request")]
    PluginSourceUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdatePreviewRequestType {
    #[default]
    #[serde(rename = "plugin.source.update.preview.request")]
    PluginSourceUpdatePreviewRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateSelectionGit {
    pub kind: PluginUpdateSelectionGitKind,
    pub r#ref: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateSelectionNpm {
    pub kind: PluginUpdateSelectionNpmKind,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdateApplyRequestType {
    #[default]
    #[serde(rename = "plugin.source.update.apply.request")]
    PluginSourceUpdateApplyRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateProposalExpected {
    pub identity: PluginSourceIdentity,
    #[serde(rename = "installationRoot")]
    pub installation_root: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceIdentityDirectory {
    pub kind: PluginSourceIdentityDirectoryKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceIdentityGit {
    pub kind: PluginSourceIdentityGitKind,
    pub remote: String,
    #[serde(rename = "pluginPath")]
    pub plugin_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<PluginRegistryIdentity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceIdentityNpm {
    pub kind: PluginSourceIdentityNpmKind,
    #[serde(rename = "packageName")]
    pub package_name: String,
    #[serde(rename = "pluginPath")]
    pub plugin_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<PluginRegistryIdentity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateTargetGit {
    pub kind: PluginUpdateTargetGitKind,
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateTargetNpm {
    pub kind: PluginUpdateTargetNpmKind,
    pub version: String,
    pub resolved: String,
    pub integrity: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginReloadRequestType {
    #[default]
    #[serde(rename = "plugin.reload.request")]
    PluginReloadRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginEnableRequestType {
    #[default]
    #[serde(rename = "plugin.enable.request")]
    PluginEnableRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginDisableRequestType {
    #[default]
    #[serde(rename = "plugin.disable.request")]
    PluginDisableRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSetRequiredRequestType {
    #[default]
    #[serde(rename = "plugin.set_required.request")]
    PluginSetRequiredRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRemoveRequestType {
    #[default]
    #[serde(rename = "plugin.remove.request")]
    PluginRemoveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRpcInvokeRequestType {
    #[default]
    #[serde(rename = "plugin.rpc.invoke.request")]
    PluginRpcInvokeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRpcSubscribeRequestType {
    #[default]
    #[serde(rename = "plugin.rpc.subscribe.request")]
    PluginRpcSubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineAppendRequestType {
    #[default]
    #[serde(rename = "agent.timeline.append.request")]
    AgentTimelineAppendRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineAppendRequestItem {
    pub r#type: AgentTimelineAppendRequestItemType,
    pub id: String,
    pub kind: String,
    pub version: i64,
    pub data: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsGetStatusRequestType {
    #[default]
    #[serde(rename = "agent.skills.get_status.request")]
    AgentSkillsGetStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsReconcileRequestType {
    #[default]
    #[serde(rename = "agent.skills.reconcile.request")]
    AgentSkillsReconcileRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsUninstallRequestType {
    #[default]
    #[serde(rename = "agent.skills.uninstall.request")]
    AgentSkillsUninstallRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsSaveSelectionRequestType {
    #[default]
    #[serde(rename = "agent.skills.save_selection.request")]
    AgentSkillsSaveSelectionRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillSelectionAll {
    pub mode: AgentSkillSelectionAllMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillSelectionCustom {
    pub mode: AgentSkillSelectionCustomMode,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsImportLegacySelectionRequestType {
    #[default]
    #[serde(rename = "agent.skills.import_legacy_selection.request")]
    AgentSkillsImportLegacySelectionRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GetDaemonConfigRequestMessageType {
    #[default]
    #[serde(rename = "get_daemon_config_request")]
    GetDaemonConfigRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetDaemonConfigRequestMessageType {
    #[default]
    #[serde(rename = "set_daemon_config_request")]
    SetDaemonConfigRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchRelay {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        rename = "requireProtectedSecurity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub require_protected_security: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchMcp {
    #[serde(
        rename = "injectIntoAgents",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub inject_into_agents: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchUsage {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchBrowserTools {
    /// Paseo reads a missing value as `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchProvidersValue {
    #[serde(
        rename = "paseoTools",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub paseo_tools: Option<ProviderPaseoToolsPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        rename = "additionalModels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub additional_models: Option<Vec<MutableDaemonConfigPatchProvidersValueAdditionalModelsItem>>,
    #[serde(
        rename = "shownModels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub shown_models: Option<Vec<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchMetadataGeneration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<MutableDaemonConfigPatchMetadataGenerationProvidersItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DirectoryPluginSourceSource {
    #[default]
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchDictation {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub enabled: Option<Option<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stt: Option<SpeechSettingsPatchDictationStt>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceMode {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub enabled: Option<Option<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stt: Option<SpeechSettingsPatchDictationStt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts: Option<SpeechSettingsPatchVoiceModeTts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm: Option<SpeechSettingsPatchVoiceModeLlm>,
    #[serde(
        rename = "turnDetection",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub turn_detection: Option<SpeechSettingsPatchVoiceModeTurnDetection>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ReadProjectConfigRequestMessageType {
    #[default]
    #[serde(rename = "read_project_config_request")]
    ReadProjectConfigRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WriteProjectConfigRequestMessageType {
    #[default]
    #[serde(rename = "write_project_config_request")]
    WriteProjectConfigRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoConfigRawMetadataGeneration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<PaseoConfigRawMetadataGenerationTitle>,
    #[serde(
        rename = "branchName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub branch_name: Option<PaseoConfigRawMetadataGenerationTitle>,
    #[serde(
        rename = "commitMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub commit_message: Option<PaseoConfigRawMetadataGenerationTitle>,
    #[serde(
        rename = "pullRequest",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub pull_request: Option<PaseoConfigRawMetadataGenerationTitle>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamStartMessageType {
    #[default]
    #[serde(rename = "dictation_stream_start")]
    DictationStreamStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamChunkMessageType {
    #[default]
    #[serde(rename = "dictation_stream_chunk")]
    DictationStreamChunk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamFinishMessageType {
    #[default]
    #[serde(rename = "dictation_stream_finish")]
    DictationStreamFinish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamCancelMessageType {
    #[default]
    #[serde(rename = "dictation_stream_cancel")]
    DictationStreamCancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreateAgentRequestMessageType {
    #[default]
    #[serde(rename = "create_agent_request")]
    CreateAgentRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAgentRequestMessageConfig {
    pub provider: String,
    pub cwd: String,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "toolPolicy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub tool_policy: Option<HubExecutionAgentCreateRequestToolPolicy>,
    #[serde(
        rename = "systemPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub system_prompt: Option<String>,
    #[serde(
        rename = "mcpServers",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub mcp_servers: Option<IndexMap<String, HubExecutionAgentCreateRequestMcpServersValue>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAgentRequestMessageGit {
    #[serde(
        rename = "baseBranch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub base_branch: Option<String>,
    #[serde(
        rename = "createNewBranch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub create_new_branch: Option<bool>,
    #[serde(
        rename = "newBranchName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub new_branch_name: Option<String>,
    #[serde(
        rename = "createWorktree",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub create_worktree: Option<bool>,
    #[serde(
        rename = "worktreeSlug",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_slug: Option<String>,
    #[serde(rename = "refName", default, skip_serializing_if = "Option::is_none")]
    pub ref_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<CreateAgentRequestMessageGitAction>,
    #[serde(
        rename = "checkoutSource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub checkout_source: Option<ChangeRequestCheckoutSource>,
    #[serde(
        rename = "githubPrNumber",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub github_pr_number: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChangeRequestCheckoutSourceKind {
    #[default]
    #[serde(rename = "change_request")]
    ChangeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListProviderModelsRequestMessageType {
    #[default]
    #[serde(rename = "list_provider_models_request")]
    ListProviderModelsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListProviderModesRequestMessageType {
    #[default]
    #[serde(rename = "list_provider_modes_request")]
    ListProviderModesRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListProviderFeaturesRequestMessageType {
    #[default]
    #[serde(rename = "list_provider_features_request")]
    ListProviderFeaturesRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderFeaturesRequestMessageDraftConfig {
    pub provider: String,
    pub cwd: String,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderControlsListRequestMessageType {
    #[default]
    #[serde(rename = "provider.controls.list.request")]
    ProviderControlsListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListAvailableProvidersRequestMessageType {
    #[default]
    #[serde(rename = "list_available_providers_request")]
    ListAvailableProvidersRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GetProvidersSnapshotRequestMessageType {
    #[default]
    #[serde(rename = "get_providers_snapshot_request")]
    GetProvidersSnapshotRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RefreshProvidersSnapshotRequestMessageType {
    #[default]
    #[serde(rename = "refresh_providers_snapshot_request")]
    RefreshProvidersSnapshotRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderDiagnosticRequestMessageType {
    #[default]
    #[serde(rename = "provider_diagnostic_request")]
    ProviderDiagnosticRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationInspectRequestMessageType {
    #[default]
    #[serde(rename = "provider.installation.inspect.request")]
    ProviderInstallationInspectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationCheckUpdatesRequestMessageType {
    #[default]
    #[serde(rename = "provider.installation.check_updates.request")]
    ProviderInstallationCheckUpdatesRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateRequestMessageType {
    #[default]
    #[serde(rename = "provider.installation.update.request")]
    ProviderInstallationUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateSubscribeRequestMessageType {
    #[default]
    #[serde(rename = "provider.installation.update.subscribe.request")]
    ProviderInstallationUpdateSubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderUsageListRequestMessageType {
    #[default]
    #[serde(rename = "provider.usage.list.request")]
    ProviderUsageListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageListReportsRequestMessageType {
    #[default]
    #[serde(rename = "usage.list_reports.request")]
    UsageListReportsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ResumeAgentRequestMessageType {
    #[default]
    #[serde(rename = "resume_agent_request")]
    ResumeAgentRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResumeAgentRequestMessageHandle {
    pub provider: String,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    #[serde(
        rename = "nativeHandle",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub native_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResumeAgentRequestMessageOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "toolPolicy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub tool_policy: Option<HubExecutionAgentCreateRequestToolPolicy>,
    #[serde(
        rename = "systemPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub system_prompt: Option<String>,
    #[serde(
        rename = "mcpServers",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub mcp_servers: Option<IndexMap<String, HubExecutionAgentCreateRequestMcpServersValue>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ImportAgentRequestMessageType {
    #[default]
    #[serde(rename = "import_agent_request")]
    ImportAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RefreshAgentRequestMessageType {
    #[default]
    #[serde(rename = "refresh_agent_request")]
    RefreshAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CancelAgentRequestMessageType {
    #[default]
    #[serde(rename = "cancel_agent_request")]
    CancelAgentRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ShutdownServerRequestMessageType {
    #[default]
    #[serde(rename = "shutdown_server_request")]
    ShutdownServerRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RestartServerRequestMessageType {
    #[default]
    #[serde(rename = "restart_server_request")]
    RestartServerRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonUpdateRequestMessageType {
    #[default]
    #[serde(rename = "daemon.update.request")]
    DaemonUpdateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentTimelineRequestMessageType {
    #[default]
    #[serde(rename = "fetch_agent_timeline_request")]
    FetchAgentTimelineRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentTimelineRequestMessageDirection {
    #[serde(rename = "tail")]
    Tail,
    #[serde(rename = "before")]
    Before,
    #[serde(rename = "after")]
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentTimelineRequestMessageProjection {
    #[serde(rename = "projected")]
    Projected,
    #[serde(rename = "canonical")]
    Canonical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineSearchRequestMessageType {
    #[default]
    #[serde(rename = "agent.timeline.search.request")]
    AgentTimelineSearchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineListPromptsRequestMessageType {
    #[default]
    #[serde(rename = "agent.timeline.list_prompts.request")]
    AgentTimelineListPromptsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentListRequestMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.list.request")]
    AgentProviderSubagentsListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentsArchiveRequestMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.archive.request")]
    AgentProviderSubagentsArchiveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentBackgroundWorkListRequestMessageType {
    #[default]
    #[serde(rename = "agent.background_work.list.request")]
    AgentBackgroundWorkListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentBackgroundWorkStopRequestMessageType {
    #[default]
    #[serde(rename = "agent.background_work.stop.request")]
    AgentBackgroundWorkStopRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueueSyncRequestMessageType {
    #[default]
    #[serde(rename = "agent.queue.sync.request")]
    AgentQueueSyncRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncRequestMessageArgs {
    #[serde(rename = "agentId")]
    pub agent_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncPageRequestDirection {
    #[serde(rename = "tail")]
    Tail,
    #[serde(rename = "after")]
    After,
    #[serde(rename = "before")]
    Before,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchivedWorkspaceHeadSyncRequestMessageType {
    #[default]
    #[serde(rename = "workspace.archive.sync.request")]
    WorkspaceArchiveSyncRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncRequestMessageArgs {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchivedAgentHeadSyncRequestMessageType {
    #[default]
    #[serde(rename = "agent.archive.sync.request")]
    AgentArchiveSyncRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncRequestMessageArgs {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueueWithdrawRequestMessageType {
    #[default]
    #[serde(rename = "agent.queue.withdraw.request")]
    AgentQueueWithdrawRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueuePromoteRequestMessageType {
    #[default]
    #[serde(rename = "agent.queue.promote.request")]
    AgentQueuePromoteRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentTimelineRequestMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.timeline.get.request")]
    AgentProviderSubagentsTimelineGetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderSubagentTimelineRequestMessageDirection {
    #[serde(rename = "tail")]
    Tail,
    #[serde(rename = "before")]
    Before,
    #[serde(rename = "after")]
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentTimelineSubscriptionRequestMessageType {
    #[default]
    #[serde(rename = "agent.timeline.set_subscription.request")]
    AgentTimelineSetSubscriptionRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentForkContextRequestMessageType {
    #[default]
    #[serde(rename = "agent.fork_context.request")]
    AgentForkContextRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModeRequestMessageType {
    #[default]
    #[serde(rename = "set_agent_mode_request")]
    SetAgentModeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModelRequestMessageType {
    #[default]
    #[serde(rename = "set_agent_model_request")]
    SetAgentModelRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentThinkingRequestMessageType {
    #[default]
    #[serde(rename = "set_agent_thinking_request")]
    SetAgentThinkingRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentFeatureRequestMessageType {
    #[default]
    #[serde(rename = "set_agent_feature_request")]
    SetAgentFeatureRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentConfigApplyRequestMessageType {
    #[default]
    #[serde(rename = "agent.config.apply.request")]
    AgentConfigApplyRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentDetachRequestMessageType {
    #[default]
    #[serde(rename = "agent.detach.request")]
    AgentDetachRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentRewindRequestMessageType {
    #[default]
    #[serde(rename = "agent.rewind.request")]
    AgentRewindRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionResponseMessageType {
    #[default]
    #[serde(rename = "agent_permission_response")]
    AgentPermissionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionResponseAllow {
    pub behavior: AgentPermissionResponseAllowBehavior,
    #[serde(
        rename = "selectedActionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub selected_action_id: Option<String>,
    #[serde(
        rename = "updatedInput",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub updated_input: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "updatedPermissions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub updated_permissions: Option<Vec<IndexMap<String, Value>>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionResponseDeny {
    pub behavior: AgentPermissionResponseDenyBehavior,
    #[serde(
        rename = "selectedActionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub selected_action_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupt: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffSubscribeRequestType {
    #[default]
    #[serde(rename = "diff.subscribe.request")]
    DiffSubscribeRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffEndpointRev {
    pub kind: DiffEndpointRevKind,
    pub rev: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffEndpointIndex {
    pub kind: DiffEndpointIndexKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffEndpointWorktree {
    pub kind: DiffEndpointWorktreeKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffEndpointEmpty {
    pub kind: DiffEndpointEmptyKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffUnsubscribeRequestType {
    #[default]
    #[serde(rename = "diff.unsubscribe.request")]
    DiffUnsubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutStatusRequestType {
    #[default]
    #[serde(rename = "checkout_status_request")]
    CheckoutStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutDiffGetRequestType {
    #[default]
    #[serde(rename = "checkout.diff.get.request")]
    CheckoutDiffGetRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetRequestCompare {
    pub mode: CheckoutDiffGetRequestCompareMode,
    #[serde(rename = "baseRef", default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    #[serde(
        rename = "ignoreWhitespace",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub ignore_whitespace: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscribeCheckoutDiffRequestType {
    #[default]
    #[serde(rename = "subscribe_checkout_diff_request")]
    SubscribeCheckoutDiffRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UnsubscribeCheckoutDiffRequestType {
    #[default]
    #[serde(rename = "unsubscribe_checkout_diff_request")]
    UnsubscribeCheckoutDiffRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutCommitRequestType {
    #[default]
    #[serde(rename = "checkout_commit_request")]
    CheckoutCommitRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutMergeRequestType {
    #[default]
    #[serde(rename = "checkout_merge_request")]
    CheckoutMergeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutMergeRequestStrategy {
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "squash")]
    Squash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutMergeFromBaseRequestType {
    #[default]
    #[serde(rename = "checkout_merge_from_base_request")]
    CheckoutMergeFromBaseRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPullRequestType {
    #[default]
    #[serde(rename = "checkout_pull_request")]
    CheckoutPullRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPushRequestType {
    #[default]
    #[serde(rename = "checkout_push_request")]
    CheckoutPushRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutRefreshRequestType {
    #[default]
    #[serde(rename = "checkout.refresh.request")]
    CheckoutRefreshRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutDiscardChangesRequestType {
    #[default]
    #[serde(rename = "checkout.discard_changes.request")]
    CheckoutDiscardChangesRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPrCreateRequestType {
    #[default]
    #[serde(rename = "checkout_pr_create_request")]
    CheckoutPrCreateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPrMergeRequestType {
    #[default]
    #[serde(rename = "checkout_pr_merge_request")]
    CheckoutPrMergeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutPrMergeRequestMergeMethod {
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "squash")]
    Squash,
    #[serde(rename = "rebase")]
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutForgeSetAutoMergeRequestType {
    #[default]
    #[serde(rename = "checkout.forge.set_auto_merge.request")]
    CheckoutForgeSetAutoMergeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutForgeSetAutoMergeRequestMergeMethod {
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "squash")]
    Squash,
    #[serde(rename = "rebase")]
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutGithubSetAutoMergeRequestType {
    #[default]
    #[serde(rename = "checkout.github.set_auto_merge.request")]
    CheckoutGithubSetAutoMergeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutGithubSetAutoMergeRequestMergeMethod {
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "squash")]
    Squash,
    #[serde(rename = "rebase")]
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutCommitsListRequestType {
    #[default]
    #[serde(rename = "checkout.commits.list.request")]
    CheckoutCommitsListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutWorktreesListRequestType {
    #[default]
    #[serde(rename = "checkout.worktrees.list.request")]
    CheckoutWorktreesListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutCommitFileDiffRequestType {
    #[default]
    #[serde(rename = "checkout.commits.file_diff.request")]
    CheckoutCommitsFileDiffRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutForgeGetCheckDetailsRequestType {
    #[default]
    #[serde(rename = "checkout.forge.get_check_details.request")]
    CheckoutForgeGetCheckDetailsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutGithubGetCheckDetailsRequestType {
    #[default]
    #[serde(rename = "checkout.github.get_check_details.request")]
    CheckoutGithubGetCheckDetailsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPrStatusRequestType {
    #[default]
    #[serde(rename = "checkout_pr_status_request")]
    CheckoutPrStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineRequestType {
    #[default]
    #[serde(rename = "pull_request_timeline_request")]
    PullRequestTimelineRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutSwitchBranchRequestType {
    #[default]
    #[serde(rename = "checkout_switch_branch_request")]
    CheckoutSwitchBranchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutRenameBranchRequestType {
    #[default]
    #[serde(rename = "checkout.rename_branch.request")]
    CheckoutRenameBranchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StashSaveRequestType {
    #[default]
    #[serde(rename = "stash_save_request")]
    StashSaveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StashPopRequestType {
    #[default]
    #[serde(rename = "stash_pop_request")]
    StashPopRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StashListRequestType {
    #[default]
    #[serde(rename = "stash_list_request")]
    StashListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ValidateBranchRequestType {
    #[default]
    #[serde(rename = "validate_branch_request")]
    ValidateBranchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BranchSuggestionsRequestType {
    #[default]
    #[serde(rename = "branch_suggestions_request")]
    BranchSuggestionsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BranchSuggestionsRequestRefMode {
    #[default]
    #[serde(rename = "exact")]
    Exact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ForgeSearchRequestType {
    #[default]
    #[serde(rename = "forge.search.request")]
    ForgeSearchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GitHubSearchRequestType {
    #[default]
    #[serde(rename = "github_search_request")]
    GithubSearchRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DirectorySuggestionsRequestType {
    #[default]
    #[serde(rename = "directory_suggestions_request")]
    DirectorySuggestionsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DirectorySuggestionsRequestMatchMode {
    #[serde(rename = "fuzzy")]
    Fuzzy,
    #[serde(rename = "suffix")]
    Suffix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PaseoWorktreeListRequestType {
    #[default]
    #[serde(rename = "paseo_worktree_list_request")]
    PaseoWorktreeListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PaseoWorktreeArchiveRequestType {
    #[default]
    #[serde(rename = "paseo_worktree_archive_request")]
    PaseoWorktreeArchiveRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PaseoWorktreeArchiveRequestScope {
    #[serde(rename = "workspace")]
    Workspace,
    #[serde(rename = "worktree")]
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreatePaseoWorktreeRequestType {
    #[default]
    #[serde(rename = "create_paseo_worktree_request")]
    CreatePaseoWorktreeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreatePaseoWorktreeRequestAction {
    #[serde(rename = "branch-off")]
    BranchOff,
    #[serde(rename = "checkout")]
    Checkout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupStatusRequestType {
    #[default]
    #[serde(rename = "workspace_setup_status_request")]
    WorkspaceSetupStatusRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupSubscribeRequestType {
    #[default]
    #[serde(rename = "workspace.setup.subscribe.request")]
    WorkspaceSetupSubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupRunRequestType {
    #[default]
    #[serde(rename = "workspace.setup.run.request")]
    WorkspaceSetupRunRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LegacyListAvailableEditorsRequestType {
    #[default]
    #[serde(rename = "list_available_editors_request")]
    ListAvailableEditorsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LegacyOpenInEditorRequestType {
    #[default]
    #[serde(rename = "open_in_editor_request")]
    OpenInEditorRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LegacyOpenInEditorRequestMode {
    #[serde(rename = "open")]
    Open,
    #[serde(rename = "reveal")]
    Reveal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OpenProjectRequestType {
    #[default]
    #[serde(rename = "open_project_request")]
    OpenProjectRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectAddRequestType {
    #[default]
    #[serde(rename = "project.add.request")]
    ProjectAddRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectCreateDirectoryRequestType {
    #[default]
    #[serde(rename = "project.create_directory.request")]
    ProjectCreateDirectoryRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesRequestType {
    #[default]
    #[serde(rename = "workspace.github.search_repositories.request")]
    WorkspaceGithubSearchRepositoriesRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectGithubCloneRequestType {
    #[default]
    #[serde(rename = "project.github.clone.request")]
    ProjectGithubCloneRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchiveWorkspaceRequestType {
    #[default]
    #[serde(rename = "archive_workspace_request")]
    ArchiveWorkspaceRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceCreateRequestType {
    #[default]
    #[serde(rename = "workspace.create.request")]
    WorkspaceCreateRequest,
}

crate::wire::tagged_union! {
    pub enum WorkspaceCreateRequestSource by "kind" {
        Directory(Box<WorkspaceCreateRequestSourceDirectory>) = "directory",
        ManagedDirectory(Box<WorkspaceCreateRequestSourceManagedDirectory>) = "managed_directory",
        Worktree(Box<WorkspaceCreateRequestSourceWorktree>) = "worktree",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentCreateRequestType {
    #[default]
    #[serde(rename = "agent.create.request")]
    AgentCreateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreationSubscribeRequestType {
    #[default]
    #[serde(rename = "creation.subscribe.request")]
    CreationSubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSubscribeRequestKind {
    #[serde(rename = "workspace")]
    Workspace,
    #[serde(rename = "agent")]
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceClearAttentionRequestType {
    #[default]
    #[serde(rename = "workspace.clear_attention.request")]
    WorkspaceClearAttentionRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspaceClearAttentionRequestWorkspaceId {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceMarkUnreadRequestType {
    #[default]
    #[serde(rename = "workspace.mark_unread.request")]
    WorkspaceMarkUnreadRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileExplorerRequestType {
    #[default]
    #[serde(rename = "file_explorer_request")]
    FileExplorerRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileExplorerRequestMode {
    #[serde(rename = "list")]
    List,
    #[serde(rename = "file")]
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileSubscribeRequestType {
    #[default]
    #[serde(rename = "fs.file.subscribe.request")]
    FsFileSubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileUnsubscribeRequestType {
    #[default]
    #[serde(rename = "fs.file.unsubscribe.request")]
    FsFileUnsubscribeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileWriteRequestType {
    #[default]
    #[serde(rename = "fs.file.write.request")]
    FsFileWriteRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileWriteRequestContentEncoding {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "base64")]
    Base64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryCreateRequestType {
    #[default]
    #[serde(rename = "fs.entry.create.request")]
    FsEntryCreateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileEntryCreateRequestKind {
    #[serde(rename = "file")]
    File,
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryRenameRequestType {
    #[default]
    #[serde(rename = "fs.entry.rename.request")]
    FsEntryRenameRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryDuplicateRequestType {
    #[default]
    #[serde(rename = "fs.entry.duplicate.request")]
    FsEntryDuplicateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryDeleteRequestType {
    #[default]
    #[serde(rename = "fs.entry.delete.request")]
    FsEntryDeleteRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconRequestType {
    #[default]
    #[serde(rename = "project_icon_request")]
    ProjectIconRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconGetRequestType {
    #[default]
    #[serde(rename = "project.icon.get.request")]
    ProjectIconGetRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileDownloadTokenRequestType {
    #[default]
    #[serde(rename = "file_download_token_request")]
    FileDownloadTokenRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileUploadRequestType {
    #[default]
    #[serde(rename = "file.upload.request")]
    FileUploadRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ClearAgentAttentionMessageType {
    #[default]
    #[serde(rename = "clear_agent_attention")]
    ClearAgentAttention,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClearAgentAttentionMessageAgentId {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ClientHeartbeatMessageType {
    #[default]
    #[serde(rename = "client_heartbeat")]
    ClientHeartbeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClientHeartbeatMessageDeviceType {
    #[serde(rename = "web")]
    Web,
    #[serde(rename = "mobile")]
    Mobile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PingMessageType {
    #[default]
    #[serde(rename = "ping")]
    Ping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListCommandsRequestType {
    #[default]
    #[serde(rename = "list_commands_request")]
    ListCommandsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RegisterPushTokenMessageType {
    #[default]
    #[serde(rename = "register_push_token")]
    RegisterPushToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PushUnregisterRequestType {
    #[default]
    #[serde(rename = "push.unregister.request")]
    PushUnregisterRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListTerminalsRequestType {
    #[default]
    #[serde(rename = "list_terminals_request")]
    ListTerminalsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscribeTerminalsRequestType {
    #[default]
    #[serde(rename = "subscribe_terminals_request")]
    SubscribeTerminalsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UnsubscribeTerminalsRequestType {
    #[default]
    #[serde(rename = "unsubscribe_terminals_request")]
    UnsubscribeTerminalsRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreateTerminalRequestType {
    #[default]
    #[serde(rename = "create_terminal_request")]
    CreateTerminalRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTerminalRequestSize {
    pub rows: i64,
    pub cols: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RenameTerminalRequestType {
    #[default]
    #[serde(rename = "terminal.rename.request")]
    TerminalRenameRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StartWorkspaceScriptRequestType {
    #[default]
    #[serde(rename = "start_workspace_script_request")]
    StartWorkspaceScriptRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptListRequestType {
    #[default]
    #[serde(rename = "workspace.script.list.request")]
    WorkspaceScriptListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptStartRequestType {
    #[default]
    #[serde(rename = "workspace.script.start.request")]
    WorkspaceScriptStartRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptStopRequestType {
    #[default]
    #[serde(rename = "workspace.script.stop.request")]
    WorkspaceScriptStopRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptTunnelOpenRequestType {
    #[default]
    #[serde(rename = "workspace.script.tunnel.open.request")]
    WorkspaceScriptTunnelOpenRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptTunnelCloseRequestType {
    #[default]
    #[serde(rename = "workspace.script.tunnel.close.request")]
    WorkspaceScriptTunnelCloseRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscribeTerminalRequestType {
    #[default]
    #[serde(rename = "subscribe_terminal_request")]
    SubscribeTerminalRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalRequestRestore {
    pub mode: SubscribeTerminalRequestRestoreMode,
    #[serde(
        rename = "scrollbackLines",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub scrollback_lines: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SubscribeTerminalRequestRestoreSize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UnsubscribeTerminalRequestType {
    #[default]
    #[serde(rename = "unsubscribe_terminal_request")]
    UnsubscribeTerminalRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalInputType {
    #[default]
    #[serde(rename = "terminal_input")]
    TerminalInput,
}

crate::wire::tagged_union! {
    pub enum TerminalInputMessage by "type" {
        Input(Box<TerminalInputMessageInput>) = "input",
        Resize(Box<TerminalInputMessageResize>) = "resize",
        Mouse(Box<TerminalInputMessageMouse>) = "mouse",
        Palette(Box<TerminalInputMessagePalette>) = "palette",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum KillTerminalRequestType {
    #[default]
    #[serde(rename = "kill_terminal_request")]
    KillTerminalRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CaptureTerminalRequestType {
    #[default]
    #[serde(rename = "capture_terminal_request")]
    CaptureTerminalRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatCreateRequestType {
    #[default]
    #[serde(rename = "chat/create")]
    ChatCreate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatListRequestType {
    #[default]
    #[serde(rename = "chat/list")]
    ChatList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatInspectRequestType {
    #[default]
    #[serde(rename = "chat/inspect")]
    ChatInspect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatDeleteRequestType {
    #[default]
    #[serde(rename = "chat/delete")]
    ChatDelete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatPostRequestType {
    #[default]
    #[serde(rename = "chat/post")]
    ChatPost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatReadRequestType {
    #[default]
    #[serde(rename = "chat/read")]
    ChatRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatWaitRequestType {
    #[default]
    #[serde(rename = "chat/wait")]
    ChatWait,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCreateRequestType {
    #[default]
    #[serde(rename = "schedule/create")]
    ScheduleCreate,
}

crate::wire::tagged_union! {
    pub enum ScheduleCreateRequestTarget by "type" {
        Self_(Box<ScheduleCreateRequestTargetSelf>) = "self",
        Agent(Box<ScheduleCreateRequestTargetAgent>) = "agent",
        NewAgent(Box<ScheduleCreateRequestTargetNewAgent>) = "new-agent",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCadenceEvery {
    pub r#type: ScheduleCadenceEveryType,
    #[serde(rename = "everyMs")]
    pub every_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCadenceCron {
    pub r#type: ScheduleCadenceCronType,
    pub expression: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleListRequestType {
    #[default]
    #[serde(rename = "schedule/list")]
    ScheduleList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechLocalModelsListRequestType {
    #[default]
    #[serde(rename = "speech.local_models.list.request")]
    SpeechLocalModelsListRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechLocalModelsDownloadRequestType {
    #[default]
    #[serde(rename = "speech.local_models.download.request")]
    SpeechLocalModelsDownloadRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechLocalModelsDeleteRequestType {
    #[default]
    #[serde(rename = "speech.local_models.delete.request")]
    SpeechLocalModelsDeleteRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleInspectRequestType {
    #[default]
    #[serde(rename = "schedule/inspect")]
    ScheduleInspect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleLogsRequestType {
    #[default]
    #[serde(rename = "schedule/logs")]
    ScheduleLogs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SchedulePauseRequestType {
    #[default]
    #[serde(rename = "schedule/pause")]
    SchedulePause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleResumeRequestType {
    #[default]
    #[serde(rename = "schedule/resume")]
    ScheduleResume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleDeleteRequestType {
    #[default]
    #[serde(rename = "schedule/delete")]
    ScheduleDelete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleRunOnceRequestType {
    #[default]
    #[serde(rename = "schedule/run-once")]
    ScheduleRunOnce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleUpdateRequestType {
    #[default]
    #[serde(rename = "schedule/update")]
    ScheduleUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleUpdateRequestNewAgentConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "modeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub mode_id: Option<Option<String>>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "archiveOnFinish",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub archive_on_finish: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<ScheduleUpdateRequestNewAgentConfigIsolation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopRunRequestType {
    #[default]
    #[serde(rename = "loop/run")]
    LoopRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopListRequestType {
    #[default]
    #[serde(rename = "loop/list")]
    LoopList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopInspectRequestType {
    #[default]
    #[serde(rename = "loop/inspect")]
    LoopInspect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopLogsRequestType {
    #[default]
    #[serde(rename = "loop/logs")]
    LoopLogs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopStopRequestType {
    #[default]
    #[serde(rename = "loop/stop")]
    LoopStop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSPongMessageType {
    #[default]
    #[serde(rename = "pong")]
    Pong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSSessionOutboundType {
    #[default]
    #[serde(rename = "session")]
    Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonClientsListResponseType {
    #[default]
    #[serde(rename = "daemon.clients.list.response")]
    DaemonClientsListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonClientsListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub sessions: Vec<DaemonSessionSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonClientsChangedType {
    #[default]
    #[serde(rename = "daemon.clients.changed")]
    DaemonClientsChanged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonClientsChangedPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub sessions: Vec<DaemonSessionSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsListResponseType {
    #[default]
    #[serde(rename = "hosts.list.response")]
    HostsListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub directory: HostDirectory,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostDirectorySelf {
    #[serde(rename = "serverId")]
    pub server_id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostSummarySource {
    pub id: String,
    pub key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HostSummaryStatus {
    #[serde(rename = "connecting")]
    Connecting,
    #[serde(rename = "online")]
    Online,
    #[serde(rename = "offline")]
    Offline,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "disabled")]
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostSummaryError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsChangedType {
    #[default]
    #[serde(rename = "hosts.changed")]
    HostsChanged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsChangedPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub directory: HostDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsAddResponseType {
    #[default]
    #[serde(rename = "hosts.add.response")]
    HostsAddResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsAddResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub host: HostSummary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsUpdateResponseType {
    #[default]
    #[serde(rename = "hosts.update.response")]
    HostsUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub host: HostSummary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRemoveResponseType {
    #[default]
    #[serde(rename = "hosts.remove.response")]
    HostsRemoveResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRemoveResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsLinkOpenResponseType {
    #[default]
    #[serde(rename = "hosts.link.open.response")]
    HostsLinkOpenResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsLinkOpenResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "routeId")]
    pub route_id: String,
    #[serde(
        rename = "flowControl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub flow_control: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRouteOpenResponseType {
    #[default]
    #[serde(rename = "hosts.route.open.response")]
    HostsRouteOpenResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteOpenResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "routeId")]
    pub route_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRouteFrameType {
    #[default]
    #[serde(rename = "hosts.route.frame")]
    HostsRouteFrame,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteFramePayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub data: String,
    pub binary: False,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostsRouteClosedType {
    #[default]
    #[serde(rename = "hosts.route.closed")]
    HostsRouteClosed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostsRouteClosedPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelProvidersListResponseType {
    #[default]
    #[serde(rename = "tunnel.providers.list.response")]
    TunnelProvidersListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelProvidersListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub providers: Vec<TunnelProviderInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelProviderAvailabilityAvailable {
    pub status: TunnelProviderAvailabilityAvailableStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelProviderAvailabilityUnavailable {
    pub status: TunnelProviderAvailabilityUnavailableStatus,
    pub reason: String,
    #[serde(
        rename = "installUrl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub install_url: Option<String>,
    #[serde(rename = "fixHint", default, skip_serializing_if = "Option::is_none")]
    pub fix_hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposuresListResponseType {
    #[default]
    #[serde(rename = "tunnel.exposures.list.response")]
    TunnelExposuresListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposuresListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub exposures: Vec<TunnelExposure>,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposureChangedType {
    #[default]
    #[serde(rename = "tunnel.exposure.changed")]
    TunnelExposureChanged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureChangedPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub exposure: TunnelExposure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposureOpenResponseType {
    #[default]
    #[serde(rename = "tunnel.exposure.open.response")]
    TunnelExposureOpenResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureOpenResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub exposure: TunnelExposure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelExposureCloseResponseType {
    #[default]
    #[serde(rename = "tunnel.exposure.close.response")]
    TunnelExposureCloseResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelExposureCloseResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "exposureId")]
    pub exposure_id: String,
    pub closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerGetStatusResponseType {
    #[default]
    #[serde(rename = "mcp_server.get_status.response")]
    McpServerGetStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerGetStatusResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: McpServerStatus,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerStatusChangedType {
    #[default]
    #[serde(rename = "mcp_server.status.changed")]
    McpServerStatusChanged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerStatusChangedPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub status: McpServerStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerConfigureResponseType {
    #[default]
    #[serde(rename = "mcp_server.configure.response")]
    McpServerConfigureResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerConfigureResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: McpServerStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerAccessListResponseType {
    #[default]
    #[serde(rename = "mcp_server.access.list.response")]
    McpServerAccessListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerAccessListResponsePayload {
    pub credentials: Vec<McpServerCredential>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<Vec<McpServerApproval>>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerAccessChangedType {
    #[default]
    #[serde(rename = "mcp_server.access.changed")]
    McpServerAccessChanged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerAccessChangedPayload {
    pub credentials: Vec<McpServerCredential>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<Vec<McpServerApproval>>,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerTokensCreateResponseType {
    #[default]
    #[serde(rename = "mcp_server.tokens.create.response")]
    McpServerTokensCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerTokensCreateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub credential: McpServerCredential,
    pub token: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerCredentialsRevokeResponseType {
    #[default]
    #[serde(rename = "mcp_server.credentials.revoke.response")]
    McpServerCredentialsRevokeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerCredentialsRevokeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "credentialId")]
    pub credential_id: String,
    pub revoked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerApprovalsDecideResponseType {
    #[default]
    #[serde(rename = "mcp_server.approvals.decide.response")]
    McpServerApprovalsDecideResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApprovalsDecideResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "approvalId")]
    pub approval_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum McpServerApprovalCodesCreateResponseType {
    #[default]
    #[serde(rename = "mcp_server.approval_codes.create.response")]
    McpServerApprovalCodesCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerApprovalCodesCreateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub code: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum NetworkTunnelCreateTicketResponseType {
    #[default]
    #[serde(rename = "network.tunnel.create_ticket.response")]
    NetworkTunnelCreateTicketResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkTunnelCreateTicketResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub ticket: String,
    #[serde(rename = "expiresAtMs")]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserHostRegisterResponseType {
    #[default]
    #[serde(rename = "browser.host.register.response")]
    BrowserHostRegisterResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserHostRegisterResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscriptionReleaseResponseType {
    #[default]
    #[serde(rename = "subscription.release.response")]
    SubscriptionReleaseResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionReleaseResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SessionEventsSetSubscriptionResponseType {
    #[default]
    #[serde(rename = "session.events.set_subscription.response")]
    SessionEventsSetSubscriptionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionEventsSetSubscriptionResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateResponseType {
    #[default]
    #[serde(rename = "hub.execution.agent.create.response")]
    HubExecutionAgentCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "executionId")]
    pub execution_id: String,
    #[serde(rename = "agentId", deserialize_with = "crate::wire::required")]
    pub agent_id: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub agent: Option<AgentSnapshotPayload>,
    pub success: bool,
    #[serde(
        rename = "toolPolicyApplied",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub tool_policy_applied: Option<True>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<HubExecutionAgentCreateResponsePayloadError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSnapshotPayloadActiveTurn {
    #[serde(rename = "turnId")]
    pub turn_id: String,
    #[serde(rename = "startedAt", deserialize_with = "crate::wire::required")]
    pub started_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSnapshotPayloadCapabilities {
    #[serde(rename = "supportsStreaming")]
    pub supports_streaming: bool,
    #[serde(rename = "supportsSessionPersistence")]
    pub supports_session_persistence: bool,
    #[serde(
        rename = "supportsSessionListing",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub supports_session_listing: Option<bool>,
    #[serde(rename = "supportsDynamicModes")]
    pub supports_dynamic_modes: bool,
    #[serde(rename = "supportsMcpServers")]
    pub supports_mcp_servers: bool,
    #[serde(rename = "supportsReasoningStream")]
    pub supports_reasoning_stream: bool,
    #[serde(rename = "supportsToolInvocations")]
    pub supports_tool_invocations: bool,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "supportsRewindConversation",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub supports_rewind_conversation: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "supportsRewindFiles",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub supports_rewind_files: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "supportsRewindBoth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub supports_rewind_both: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSnapshotPayloadRuntimeInfo {
    pub provider: String,
    #[serde(rename = "sessionId", deserialize_with = "crate::wire::required")]
    pub session_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub thinking_option_id: Option<Option<String>>,
    #[serde(
        rename = "modeId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub mode_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSnapshotPayloadLastUsage {
    #[serde(
        rename = "inputTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub input_tokens: Option<Number>,
    #[serde(
        rename = "cachedInputTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cached_input_tokens: Option<Number>,
    #[serde(
        rename = "outputTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub output_tokens: Option<Number>,
    #[serde(
        rename = "totalCostUsd",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub total_cost_usd: Option<Number>,
    #[serde(
        rename = "contextWindowMaxTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub context_window_max_tokens: Option<Number>,
    #[serde(
        rename = "contextWindowUsedTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub context_window_used_tokens: Option<Number>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentSnapshotPayloadAttentionReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "permission")]
    Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentFeatureToggleType {
    #[default]
    #[serde(rename = "toggle")]
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentFeatureSelectType {
    #[default]
    #[serde(rename = "select")]
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentFeatureSelectDesktopTrigger {
    #[serde(rename = "icon")]
    Icon,
    #[serde(rename = "label")]
    Label,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentFeatureSelectOptionsItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "isDefault", default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentOptionToggleControlType {
    #[default]
    #[serde(rename = "toggle")]
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentOptionSelectControlType {
    #[default]
    #[serde(rename = "select")]
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentOptionSelectControlDesktopTrigger {
    #[serde(rename = "icon")]
    Icon,
    #[serde(rename = "label")]
    Label,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadMcp {
    pub server: String,
    pub tool: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadKind {
    #[serde(rename = "tool")]
    Tool,
    #[serde(rename = "plan")]
    Plan,
    #[serde(rename = "question")]
    Question,
    #[serde(rename = "mode")]
    Mode,
    #[serde(rename = "other")]
    Other,
}

crate::wire::tagged_union! {
    pub enum AgentPermissionRequestPayloadDetail by "type" {
        WorktreeSetup(Box<WorkspaceSetupSnapshotDetail>) = "worktree_setup",
        Shell(Box<AgentPermissionRequestPayloadDetailShell>) = "shell",
        Read(Box<AgentPermissionRequestPayloadDetailRead>) = "read",
        Edit(Box<AgentPermissionRequestPayloadDetailEdit>) = "edit",
        Write(Box<AgentPermissionRequestPayloadDetailWrite>) = "write",
        Search(Box<AgentPermissionRequestPayloadDetailSearch>) = "search",
        Fetch(Box<AgentPermissionRequestPayloadDetailFetch>) = "fetch",
        SubAgent(Box<AgentPermissionRequestPayloadDetailSubAgent>) = "sub_agent",
        PlainText(Box<AgentPermissionRequestPayloadDetailPlainText>) = "plain_text",
        Plan(Box<AgentPermissionRequestPayloadDetailPlan>) = "plan",
        Unknown(Box<AgentPermissionRequestPayloadDetailUnknown>) = "unknown",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadActionsItem {
    pub id: String,
    pub label: String,
    pub behavior: AgentPermissionRequestPayloadActionsItemBehavior,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<AgentPermissionRequestPayloadActionsItemVariant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<AgentPermissionRequestPayloadActionsItemIntent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentMetricTone {
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "danger")]
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentValidateResponseType {
    #[default]
    #[serde(rename = "hub.execution.agent.validate.response")]
    HubExecutionAgentValidateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentValidateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub valid: bool,
    pub issues: Vec<HubExecutionAgentValidationIssue>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HubExecutionAgentValidationIssuePathItem {
    Text(String),
    Number(Number),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionControlResponseType {
    #[default]
    #[serde(rename = "hub.execution.control.response")]
    HubExecutionControlResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionControlResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "executionId")]
    pub execution_id: String,
    pub action: HubExecutionControlAction,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentUpdateType {
    #[default]
    #[serde(rename = "hub.execution.agent.update")]
    HubExecutionAgentUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentUpdatePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "executionId")]
    pub execution_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub agent: AgentSnapshotPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentStreamType {
    #[default]
    #[serde(rename = "hub.execution.agent.stream")]
    HubExecutionAgentStream,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentStreamPayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "executionId")]
    pub execution_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub event: AgentStreamEventPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadThreadStarted {
    pub r#type: AgentStreamEventPayloadThreadStartedType,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadTurnStarted {
    pub r#type: AgentStreamEventPayloadTurnStartedType,
    pub provider: String,
    #[serde(rename = "turnId", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadTurnCompleted {
    pub r#type: AgentStreamEventPayloadTurnCompletedType,
    pub provider: String,
    #[serde(rename = "turnId", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<AgentSnapshotPayloadLastUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Vec<AgentMetric>>,
    #[serde(
        rename = "nextTurnPending",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub next_turn_pending: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadTurnFailed {
    pub r#type: AgentStreamEventPayloadTurnFailedType,
    pub provider: String,
    #[serde(rename = "turnId", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadTurnCanceled {
    pub r#type: AgentStreamEventPayloadTurnCanceledType,
    pub provider: String,
    #[serde(rename = "turnId", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub reason: String,
    #[serde(
        rename = "nextTurnPending",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub next_turn_pending: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadTimeline {
    pub r#type: AgentStreamEventPayloadTimelineType,
    pub provider: String,
    pub item: AgentTimelineItemPayload,
    #[serde(rename = "turnId", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(
        rename = "turnMetrics",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub turn_metrics: Option<Vec<AgentMetric>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadPermissionRequested {
    pub r#type: AgentStreamEventPayloadPermissionRequestedType,
    pub provider: String,
    pub request: AgentPermissionRequestPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadPermissionResolved {
    pub r#type: AgentStreamEventPayloadPermissionResolvedType,
    pub provider: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub resolution: AgentPermissionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadAttentionRequired {
    pub r#type: AgentStreamEventPayloadAttentionRequiredType,
    pub provider: String,
    pub reason: AgentStreamEventPayloadAttentionRequiredReason,
    pub timestamp: String,
    #[serde(rename = "shouldNotify")]
    pub should_notify: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification: Option<AgentStreamEventPayloadAttentionRequiredNotification>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadUserMessage {
    pub r#type: AgentTimelineItemPayloadUserMessageType,
    pub text: String,
    #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(
        rename = "clientMessageId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<UploadedImage>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadAssistantMessage {
    pub r#type: AgentTimelineItemPayloadAssistantMessageType,
    pub text: String,
    #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadReasoning {
    pub r#type: AgentTimelineItemPayloadReasoningType,
    pub text: String,
}

crate::wire::tagged_union! {
    pub enum AgentTimelineItemPayloadOption by "status" {
        Running(Box<AgentTimelineItemPayloadOptionRunning>) = "running",
        Completed(Box<AgentTimelineItemPayloadOptionCompleted>) = "completed",
        Failed(Box<AgentTimelineItemPayloadOptionFailed>) = "failed",
        Canceled(Box<AgentTimelineItemPayloadOptionCanceled>) = "canceled",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadTodo {
    pub r#type: AgentTimelineItemPayloadTodoType,
    pub items: Vec<AgentTimelineItemPayloadTodoItemsItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadError {
    pub r#type: AgentTimelineItemPayloadErrorType,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadNotification {
    pub r#type: AgentTimelineItemPayloadNotificationType,
    pub level: AgentTimelineItemPayloadNotificationLevel,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadCompaction {
    pub r#type: AgentTimelineItemPayloadCompactionType,
    pub status: AgentTimelineItemPayloadCompactionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<AgentTimelineItemPayloadCompactionTrigger>,
    #[serde(rename = "preTokens", default, skip_serializing_if = "Option::is_none")]
    pub pre_tokens: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadPlugin {
    pub r#type: AgentTimelineItemPayloadPluginType,
    pub id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    pub kind: String,
    pub version: Number,
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadProviderSwitch {
    pub r#type: AgentTimelineItemPayloadProviderSwitchType,
    #[serde(rename = "fromProvider")]
    pub from_provider: String,
    #[serde(rename = "toProvider")]
    pub to_provider: String,
    #[serde(
        rename = "fromModel",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub from_model: Option<Option<String>>,
    #[serde(
        rename = "toModel",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub to_model: Option<Option<String>>,
    #[serde(
        rename = "fromSessionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub from_session_id: Option<Option<String>>,
    #[serde(
        rename = "toSessionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub to_session_id: Option<Option<String>>,
    pub context: AgentTimelineItemPayloadProviderSwitchContext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentMessageEvent {
    #[serde(rename = "message")]
    Message,
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "errored")]
    Errored,
    #[serde(rename = "permission-required")]
    PermissionRequired,
    #[serde(rename = "closed")]
    Closed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMessageSender {
    pub id: String,
    #[serde(rename = "serverId", default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationExecuteRequestType {
    #[default]
    #[serde(rename = "browser.automation.execute.request")]
    BrowserAutomationExecuteRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationListTabsCommandCommand {
    #[default]
    #[serde(rename = "list_tabs")]
    ListTabs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationListTabsCommandArgs {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationNewTabCommandCommand {
    #[default]
    #[serde(rename = "new_tab")]
    NewTab,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNewTabCommandArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationSnapshotCommandCommand {
    #[default]
    #[serde(rename = "snapshot")]
    Snapshot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSnapshotCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationClickCommandCommand {
    #[default]
    #[serde(rename = "click")]
    Click,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationClickCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    /// Paseo reads a missing value as `"left"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<BrowserAutomationClickCommandArgsButton>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "doubleClick",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub double_click: Option<bool>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifiers: Option<Vec<BrowserAutomationClickCommandArgsModifiersItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationFillCommandCommand {
    #[default]
    #[serde(rename = "fill")]
    Fill,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationFillCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationWaitCommandCommand {
    #[default]
    #[serde(rename = "wait")]
    Wait,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationWaitCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(rename = "timeoutMs", default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationTypeCommandCommand {
    #[default]
    #[serde(rename = "type")]
    Type,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationTypeCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationKeypressCommandCommand {
    #[default]
    #[serde(rename = "keypress")]
    Keypress,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationKeypressCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    pub key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationNavigateCommandCommand {
    #[default]
    #[serde(rename = "navigate")]
    Navigate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationNavigateCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationBackCommandCommand {
    #[default]
    #[serde(rename = "back")]
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationForwardCommandCommand {
    #[default]
    #[serde(rename = "forward")]
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationReloadCommandCommand {
    #[default]
    #[serde(rename = "reload")]
    Reload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationScreenshotCommandCommand {
    #[default]
    #[serde(rename = "screenshot")]
    Screenshot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationScreenshotCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    /// Paseo reads a missing value as `false`.
    #[serde(rename = "fullPage", default, skip_serializing_if = "Option::is_none")]
    pub full_page: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationUploadCommandCommand {
    #[default]
    #[serde(rename = "upload")]
    Upload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationUploadCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    #[serde(rename = "filePaths")]
    pub file_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationSelectCommandCommand {
    #[default]
    #[serde(rename = "select")]
    Select,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationSelectCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationHoverCommandCommand {
    #[default]
    #[serde(rename = "hover")]
    Hover,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationHoverCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub r#ref: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationDragCommandCommand {
    #[default]
    #[serde(rename = "drag")]
    Drag,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationDragCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(rename = "sourceRef")]
    pub source_ref: String,
    #[serde(rename = "targetRef")]
    pub target_ref: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationLogsCommandCommand {
    #[default]
    #[serde(rename = "logs")]
    Logs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationLogsCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    /// Paseo reads a missing value as `50`.
    #[serde(
        rename = "maxEntries",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub max_entries: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationEvaluateCommandCommand {
    #[default]
    #[serde(rename = "evaluate")]
    Evaluate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationEvaluateCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub function: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationScrollCommandCommand {
    #[default]
    #[serde(rename = "scroll")]
    Scroll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationScrollCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(rename = "deltaX")]
    pub delta_x: Number,
    #[serde(rename = "deltaY")]
    pub delta_y: Number,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationResizeCommandCommand {
    #[default]
    #[serde(rename = "resize")]
    Resize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationResizeCommandArgs {
    #[serde(rename = "browserId")]
    pub browser_id: String,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BrowserAutomationCloseTabCommandCommand {
    #[default]
    #[serde(rename = "close_tab")]
    CloseTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginCatalogGetResponseType {
    #[default]
    #[serde(rename = "plugin.catalog.get.response")]
    PluginCatalogGetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginCatalogGetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugins: Vec<PluginCatalogGetResponsePayloadPluginsItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginListResponseType {
    #[default]
    #[serde(rename = "plugin.list.response")]
    PluginListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugins: Vec<PluginListItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginListItemSource {
    #[serde(rename = "directory")]
    Directory,
    #[serde(rename = "git")]
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginLogsGetResponseType {
    #[default]
    #[serde(rename = "plugin.logs.get.response")]
    PluginLogsGetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginLogsGetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    pub entries: Vec<PluginLogEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginLogEntryStream {
    #[serde(rename = "stdout")]
    Stdout,
    #[serde(rename = "stderr")]
    Stderr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginDirectoryInstallResponseType {
    #[default]
    #[serde(rename = "plugin.directory.install.response")]
    PluginDirectoryInstallResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDirectoryInstallResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginDirectoryInspectResponseType {
    #[default]
    #[serde(rename = "plugin.directory.inspect.response")]
    PluginDirectoryInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDirectoryInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceInstallResponseType {
    #[default]
    #[serde(rename = "plugin.source.install.response")]
    PluginSourceInstallResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceInstallResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceStatusResponseType {
    #[default]
    #[serde(rename = "plugin.source.status.response")]
    PluginSourceStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceStatusResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugins: Vec<PluginSourceStatusItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginSourceStatusItemSource {
    #[serde(rename = "directory")]
    Directory,
    #[serde(rename = "git")]
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRegistryListResponseType {
    #[default]
    #[serde(rename = "plugin.registry.list.response")]
    PluginRegistryListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub index: PluginListingIndex,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingIndexRegistry {
    pub name: String,
    pub url: String,
    #[serde(
        rename = "reviewPolicyUrl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub review_policy_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingIndexCategoriesItem {
    pub slug: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingAuthor {
    pub github: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingRepository {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginListingArtifact {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginScorecardSummaryHealth {
    pub grade: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginScorecardSummaryReview {
    pub status: String,
    pub score: i64,
    #[serde(rename = "noteCount", default, skip_serializing_if = "Option::is_none")]
    pub note_count: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRegistryGetResponseType {
    #[default]
    #[serde(rename = "plugin.registry.get.response")]
    PluginRegistryGetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRegistryGetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListingDetail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceUpdateResponseType {
    #[default]
    #[serde(rename = "plugin.source.update.response")]
    PluginSourceUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSourceUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugins: Vec<PluginSourceUpdateItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdatePreviewResponseType {
    #[default]
    #[serde(rename = "plugin.source.update.preview.response")]
    PluginSourceUpdatePreviewResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdatePreviewResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugins: Vec<PluginUpdatePreview>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginUpdatePreviewOutcome {
    #[serde(rename = "update")]
    Update,
    #[serde(rename = "current")]
    Current,
    #[serde(rename = "installed-newer")]
    InstalledNewer,
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdateApplyResponseType {
    #[default]
    #[serde(rename = "plugin.source.update.apply.response")]
    PluginSourceUpdateApplyResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdateApplyResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugins: Vec<PluginUpdateResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginUpdateResultOutcome {
    #[serde(rename = "updated")]
    Updated,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginReloadResponseType {
    #[default]
    #[serde(rename = "plugin.reload.response")]
    PluginReloadResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginReloadResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginEnableResponseType {
    #[default]
    #[serde(rename = "plugin.enable.response")]
    PluginEnableResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginEnableResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginDisableResponseType {
    #[default]
    #[serde(rename = "plugin.disable.response")]
    PluginDisableResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginDisableResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSetRequiredResponseType {
    #[default]
    #[serde(rename = "plugin.set_required.response")]
    PluginSetRequiredResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSetRequiredResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub plugin: PluginListItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRemoveResponseType {
    #[default]
    #[serde(rename = "plugin.remove.response")]
    PluginRemoveResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRemoveResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRpcInvokeResponseType {
    #[default]
    #[serde(rename = "plugin.rpc.invoke.response")]
    PluginRpcInvokeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcInvokeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub output: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRpcSubscribeResponseType {
    #[default]
    #[serde(rename = "plugin.rpc.subscribe.response")]
    PluginRpcSubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcSubscribeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRpcEventType {
    #[default]
    #[serde(rename = "plugin.rpc.event")]
    PluginRpcEvent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcEventPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub event: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginRpcClosedType {
    #[default]
    #[serde(rename = "plugin.rpc.closed")]
    PluginRpcClosed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRpcClosedPayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineAppendResponseType {
    #[default]
    #[serde(rename = "agent.timeline.append.response")]
    AgentTimelineAppendResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineAppendResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub seq: i64,
    pub epoch: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsGetStatusResponseType {
    #[default]
    #[serde(rename = "agent.skills.get_status.response")]
    AgentSkillsGetStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsGetStatusResponsePayload {
    pub state: AgentSkillsGetStatusResponsePayloadState,
    pub ops: Vec<AgentSkillOperation>,
    pub available: Vec<String>,
    pub installed: Vec<String>,
    pub selection: AgentSkillSelection,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillOperationAdd {
    pub kind: AgentSkillOperationAddKind,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillOperationUpdate {
    pub kind: AgentSkillOperationUpdateKind,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillOperationDelete {
    pub kind: AgentSkillOperationDeleteKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsReconcileResponseType {
    #[default]
    #[serde(rename = "agent.skills.reconcile.response")]
    AgentSkillsReconcileResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsReconcileResponsePayload {
    pub state: AgentSkillsGetStatusResponsePayloadState,
    pub ops: Vec<AgentSkillOperation>,
    pub available: Vec<String>,
    pub installed: Vec<String>,
    pub selection: AgentSkillSelection,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsUninstallResponseType {
    #[default]
    #[serde(rename = "agent.skills.uninstall.response")]
    AgentSkillsUninstallResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsUninstallResponsePayload {
    pub state: AgentSkillsGetStatusResponsePayloadState,
    pub ops: Vec<AgentSkillOperation>,
    pub available: Vec<String>,
    pub installed: Vec<String>,
    pub selection: AgentSkillSelection,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsSaveSelectionResponseType {
    #[default]
    #[serde(rename = "agent.skills.save_selection.response")]
    AgentSkillsSaveSelectionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsSaveSelectionResponsePayload {
    pub state: AgentSkillsGetStatusResponsePayloadState,
    pub ops: Vec<AgentSkillOperation>,
    pub available: Vec<String>,
    pub installed: Vec<String>,
    pub selection: AgentSkillSelection,
    #[serde(
        rename = "confirmationRequired",
        deserialize_with = "crate::wire::required"
    )]
    pub confirmation_required: Option<AgentSkillsConfirmation>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillsImportLegacySelectionResponseType {
    #[default]
    #[serde(rename = "agent.skills.import_legacy_selection.response")]
    AgentSkillsImportLegacySelectionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSkillsImportLegacySelectionResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub imported: bool,
    pub selection: AgentSkillSelection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ActivityLogMessageType {
    #[default]
    #[serde(rename = "activity_log")]
    ActivityLog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActivityLogPayloadType {
    #[serde(rename = "transcript")]
    Transcript,
    #[serde(rename = "assistant")]
    Assistant,
    #[serde(rename = "tool_call")]
    ToolCall,
    #[serde(rename = "tool_result")]
    ToolResult,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "system")]
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AssistantChunkMessageType {
    #[default]
    #[serde(rename = "assistant_chunk")]
    AssistantChunk,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantChunkMessagePayload {
    pub chunk: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AudioOutputMessageType {
    #[default]
    #[serde(rename = "audio_output")]
    AudioOutput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioOutputMessagePayload {
    pub audio: String,
    pub format: String,
    pub id: String,
    #[serde(rename = "isVoiceMode")]
    pub is_voice_mode: bool,
    #[serde(rename = "groupId", default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(
        rename = "chunkIndex",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub chunk_index: Option<i64>,
    #[serde(
        rename = "isLastChunk",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_last_chunk: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TranscriptionResultMessageType {
    #[default]
    #[serde(rename = "transcription_result")]
    TranscriptionResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionResultMessagePayload {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<Number>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "avgLogprob",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub avg_logprob: Option<Number>,
    #[serde(
        rename = "isLowConfidence",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_low_confidence: Option<bool>,
    #[serde(
        rename = "byteLength",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub byte_length: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(
        rename = "debugRecordingPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub debug_recording_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum VoiceInputStateMessageType {
    #[default]
    #[serde(rename = "voice_input_state")]
    VoiceInputState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceInputStateMessagePayload {
    #[serde(rename = "isSpeaking")]
    pub is_speaking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamAckMessageType {
    #[default]
    #[serde(rename = "dictation_stream_ack")]
    DictationStreamAck,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamAckMessagePayload {
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    #[serde(rename = "ackSeq")]
    pub ack_seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamFinishAcceptedMessageType {
    #[default]
    #[serde(rename = "dictation_stream_finish_accepted")]
    DictationStreamFinishAccepted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamFinishAcceptedMessagePayload {
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    #[serde(rename = "timeoutMs")]
    pub timeout_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamPartialMessageType {
    #[default]
    #[serde(rename = "dictation_stream_partial")]
    DictationStreamPartial,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamPartialMessagePayload {
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamFinalMessageType {
    #[default]
    #[serde(rename = "dictation_stream_final")]
    DictationStreamFinal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamFinalMessagePayload {
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    pub text: String,
    #[serde(
        rename = "debugRecordingPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub debug_recording_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DictationStreamErrorMessageType {
    #[default]
    #[serde(rename = "dictation_stream_error")]
    DictationStreamError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictationStreamErrorMessagePayload {
    #[serde(rename = "dictationId")]
    pub dictation_id: String,
    pub error: String,
    pub retryable: bool,
    #[serde(
        rename = "reasonCode",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub reason_code: Option<String>,
    #[serde(
        rename = "missingModelIds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub missing_model_ids: Option<Vec<String>>,
    #[serde(
        rename = "debugRecordingPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub debug_recording_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StatusMessageType {
    #[default]
    #[serde(rename = "status")]
    Status,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusMessagePayload {
    pub status: String,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PongMessageType {
    #[default]
    #[serde(rename = "pong")]
    Pong,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PongMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "clientSentAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_sent_at: Option<i64>,
    #[serde(rename = "serverReceivedAt")]
    pub server_received_at: i64,
    #[serde(rename = "serverSentAt")]
    pub server_sent_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PushUnregisterResponseType {
    #[default]
    #[serde(rename = "push.unregister.response")]
    PushUnregisterResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushUnregisterResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RpcErrorMessageType {
    #[default]
    #[serde(rename = "rpc_error")]
    RpcError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcErrorMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "requestType",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub request_type: Option<String>,
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArtifactMessageType {
    #[default]
    #[serde(rename = "artifact")]
    Artifact,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactMessagePayload {
    pub r#type: ArtifactMessagePayloadType,
    pub id: String,
    pub title: String,
    pub content: String,
    #[serde(rename = "isBase64")]
    pub is_base64: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentUpdateMessageType {
    #[default]
    #[serde(rename = "agent_update")]
    AgentUpdate,
}

crate::wire::tagged_union! {
    pub enum AgentUpdateMessagePayload by "kind" {
        Upsert(Box<AgentUpdateMessagePayloadUpsert>) = "upsert",
        Remove(Box<AgentUpdateMessagePayloadRemove>) = "remove",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCheckoutLitePayloadOption {
    pub cwd: String,
    #[serde(rename = "isGit")]
    pub is_git: False,
    #[serde(rename = "currentBranch")]
    pub current_branch: (),
    #[serde(rename = "remoteUrl")]
    pub remote_url: (),
    #[serde(
        rename = "worktreeRoot",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub worktree_root: Option<()>,
    #[serde(rename = "isPaseoOwnedWorktree")]
    pub is_paseo_owned_worktree: False,
    #[serde(rename = "mainRepoRoot")]
    pub main_repo_root: (),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCheckoutLitePayloadOption2 {
    pub cwd: String,
    #[serde(rename = "isGit")]
    pub is_git: True,
    #[serde(rename = "currentBranch", deserialize_with = "crate::wire::required")]
    pub current_branch: Option<String>,
    #[serde(rename = "remoteUrl", deserialize_with = "crate::wire::required")]
    pub remote_url: Option<String>,
    #[serde(
        rename = "worktreeRoot",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_root: Option<String>,
    #[serde(rename = "isPaseoOwnedWorktree")]
    pub is_paseo_owned_worktree: False,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "mainRepoRoot",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub main_repo_root: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCheckoutLitePayloadOption3 {
    pub cwd: String,
    #[serde(rename = "isGit")]
    pub is_git: True,
    #[serde(rename = "currentBranch", deserialize_with = "crate::wire::required")]
    pub current_branch: Option<String>,
    #[serde(rename = "remoteUrl", deserialize_with = "crate::wire::required")]
    pub remote_url: Option<String>,
    #[serde(
        rename = "worktreeRoot",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_root: Option<String>,
    #[serde(rename = "isPaseoOwnedWorktree")]
    pub is_paseo_owned_worktree: True,
    #[serde(rename = "mainRepoRoot")]
    pub main_repo_root: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceUpdateMessageType {
    #[default]
    #[serde(rename = "workspace_update")]
    WorkspaceUpdate,
}

crate::wire::tagged_union! {
    pub enum WorkspaceUpdateMessagePayload by "kind" {
        Upsert(Box<WorkspaceUpdateMessagePayloadUpsert>) = "upsert",
        Remove(Box<WorkspaceUpdateMessagePayloadRemove>) = "remove",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceScriptPayloadType {
    #[serde(rename = "script")]
    Script,
    #[serde(rename = "service")]
    Service,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceProjectDescriptorPayloadProjectKind {
    #[serde(rename = "git")]
    Git,
    #[serde(rename = "non_git")]
    NonGit,
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelListResponseType {
    #[default]
    #[serde(rename = "workspace.label.list.response")]
    WorkspaceLabelListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub labels: Vec<WorkspaceLabelDefinition>,
    pub sync: WorkspaceLabelListResponsePayloadSync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelUpdateType {
    #[default]
    #[serde(rename = "workspace.label.update")]
    WorkspaceLabelUpdate,
}

crate::wire::tagged_union! {
    pub enum WorkspaceLabelUpdatePayload by "kind" {
        Upsert(Box<WorkspaceLabelUpdatePayloadUpsert>) = "upsert",
        Remove(Box<WorkspaceLabelUpdatePayloadRemove>) = "remove",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelAssignmentSetResponseType {
    #[default]
    #[serde(rename = "workspace.label.assignment.set.response")]
    WorkspaceLabelAssignmentSetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelAssignmentSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub label: WorkspaceLabelDefinition,
    #[serde(rename = "workspaceLabels")]
    pub workspace_labels: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelUpdateResponseType {
    #[default]
    #[serde(rename = "workspace.label.update.response")]
    WorkspaceLabelUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub label: WorkspaceLabelDefinition,
    #[serde(rename = "affectedWorkspaceCount")]
    pub affected_workspace_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelDeleteResponseType {
    #[default]
    #[serde(rename = "workspace.label.delete.response")]
    WorkspaceLabelDeleteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDeleteResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "affectedWorkspaceCount")]
    pub affected_workspace_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelDeleteInspectResponseType {
    #[default]
    #[serde(rename = "workspace.label.delete.inspect.response")]
    WorkspaceLabelDeleteInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelDeleteInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "affectedWorkspaceCount")]
    pub affected_workspace_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectUpdateMessageType {
    #[default]
    #[serde(rename = "project.update")]
    ProjectUpdate,
}

crate::wire::tagged_union! {
    pub enum ProjectUpdateMessagePayload by "kind" {
        Upsert(Box<ProjectUpdateMessagePayloadUpsert>) = "upsert",
        Remove(Box<ProjectUpdateMessagePayloadRemove>) = "remove",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectListResponseMessageType {
    #[default]
    #[serde(rename = "project.list.response")]
    ProjectListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectListResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub projects: Vec<WorkspaceProjectDescriptorPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<ProjectListResponseMessagePayloadSync>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectSuggestionsResponseType {
    #[default]
    #[serde(rename = "project.suggestions.response")]
    ProjectSuggestionsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSuggestionsResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub suggestions: Vec<ProjectSuggestion>,
    #[serde(rename = "providerErrors")]
    pub provider_errors: Vec<ProjectSuggestionsResponsePayloadProviderErrorsItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScriptStatusUpdateMessageType {
    #[default]
    #[serde(rename = "script_status_update")]
    ScriptStatusUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptStatusUpdateMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub scripts: Vec<WorkspaceScriptPayload>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupProgressMessageType {
    #[default]
    #[serde(rename = "workspace_setup_progress")]
    WorkspaceSetupProgress,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupProgressMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub status: WorkspaceSetupProgressMessagePayloadStatus,
    pub detail: WorkspaceSetupSnapshotDetail,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "blockedSource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub blocked_source: Option<WorkspaceSetupProgressMessagePayloadBlockedSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupStatusResponseMessageType {
    #[default]
    #[serde(rename = "workspace_setup_status_response")]
    WorkspaceSetupStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupStatusResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub snapshot: Option<WorkspaceSetupSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceSetupSnapshotStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "blocked")]
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSnapshotDetail {
    pub r#type: WorkspaceSetupSnapshotDetailType,
    #[serde(rename = "worktreePath")]
    pub worktree_path: String,
    #[serde(rename = "branchName")]
    pub branch_name: String,
    pub log: String,
    pub commands: Vec<WorkspaceSetupSnapshotDetailCommandsItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSnapshotBlockedSource {
    pub kind: WorkspaceSetupSnapshotBlockedSourceKind,
    pub forge: String,
    pub number: i64,
    #[serde(rename = "headRepository")]
    pub head_repository: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupSubscribeResponseType {
    #[default]
    #[serde(rename = "workspace.setup.subscribe.response")]
    WorkspaceSetupSubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSubscribeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub snapshot: Option<WorkspaceSetupSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupRunResponseMessageType {
    #[default]
    #[serde(rename = "workspace.setup.run.response")]
    WorkspaceSetupRunResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupRunResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub started: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamMessageType {
    #[default]
    #[serde(rename = "agent_stream")]
    AgentStream,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub event: AgentStreamEventPayload,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epoch: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStatusMessageType {
    #[default]
    #[serde(rename = "agent_status")]
    AgentStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStatusMessagePayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub status: String,
    pub info: AgentSnapshotPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentsResponseMessageType {
    #[default]
    #[serde(rename = "fetch_agents_response")]
    FetchAgentsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub subscription_id: Option<Option<String>>,
    pub entries: Vec<FetchAgentsResponseMessagePayloadEntriesItem>,
    #[serde(rename = "pageInfo")]
    pub page_info: FetchAgentsResponseMessagePayloadPageInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<ProjectListResponseMessagePayloadSync>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSearchMatchRangesItem {
    pub start: i64,
    pub length: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentHistoryResponseMessageType {
    #[default]
    #[serde(rename = "fetch_agent_history_response")]
    FetchAgentHistoryResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentHistoryResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub entries: Vec<FetchAgentsResponseMessagePayloadEntriesItem>,
    #[serde(rename = "pageInfo")]
    pub page_info: FetchAgentsResponseMessagePayloadPageInfo,
    #[serde(
        rename = "searchTruncated",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub search_truncated: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchRecentProviderSessionsResponseMessageType {
    #[default]
    #[serde(rename = "fetch_recent_provider_sessions_response")]
    FetchRecentProviderSessionsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchRecentProviderSessionsResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub entries: Vec<RecentProviderSessionDescriptorPayload>,
    #[serde(
        rename = "filteredAlreadyImportedCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub filtered_already_imported_count: Option<i64>,
    #[serde(
        rename = "providerErrors",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_errors:
        Option<Vec<FetchRecentProviderSessionsResponseMessagePayloadProviderErrorsItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchWorkspacesResponseMessageType {
    #[default]
    #[serde(rename = "fetch_workspaces_response")]
    FetchWorkspacesResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub subscription_id: Option<Option<String>>,
    pub entries: Vec<CreationSnapshotWorkspace>,
    /// Paseo reads a missing value as `[]`.
    #[serde(
        rename = "emptyProjects",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub empty_projects: Option<Vec<WorkspaceProjectDescriptorPayload>>,
    #[serde(rename = "pageInfo")]
    pub page_info: FetchWorkspacesResponseMessagePayloadPageInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<ProjectListResponseMessagePayloadSync>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchWorkspaceResponseMessageType {
    #[default]
    #[serde(rename = "fetch_workspace_response")]
    FetchWorkspaceResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspaceResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub workspace: Option<CreationSnapshotWorkspace>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectAddResponseType {
    #[default]
    #[serde(rename = "project.add.response")]
    ProjectAddResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectAddResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub project: Option<WorkspaceProjectDescriptorPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "errorCode",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error_code: Option<Option<ProjectAddResponsePayloadErrorCode>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectCreateDirectoryResponseType {
    #[default]
    #[serde(rename = "project.create_directory.response")]
    ProjectCreateDirectoryResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCreateDirectoryResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "directoryPath", deserialize_with = "crate::wire::required")]
    pub directory_path: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub project: Option<WorkspaceProjectDescriptorPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "errorCode", deserialize_with = "crate::wire::required")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OpenProjectResponseMessageType {
    #[default]
    #[serde(rename = "open_project_response")]
    OpenProjectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenProjectResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub workspace: Option<CreationSnapshotWorkspace>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "errorCode",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error_code: Option<Option<OpenProjectResponseMessagePayloadErrorCode>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesResponseType {
    #[default]
    #[serde(rename = "workspace.github.search_repositories.response")]
    WorkspaceGithubSearchRepositoriesResponse,
}

crate::wire::tagged_union! {
    pub enum WorkspaceGithubSearchRepositoriesResponsePayload by "status" {
        Success(Box<WorkspaceGithubSearchRepositoriesResponsePayloadSuccess>) = "success",
        Unavailable(Box<WorkspaceGithubSearchRepositoriesResponsePayloadUnavailable>) = "unavailable",
        Unauthenticated(Box<WorkspaceGithubSearchRepositoriesResponsePayloadUnauthenticated>) = "unauthenticated",
        Error(Box<WorkspaceGithubSearchRepositoriesResponsePayloadError>) = "error",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GithubRepositoryVisibility {
    #[serde(rename = "public")]
    Public,
    #[serde(rename = "private")]
    Private,
    #[serde(rename = "internal")]
    Internal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectGithubCloneResponseType {
    #[default]
    #[serde(rename = "project.github.clone.response")]
    ProjectGithubCloneResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectGithubCloneResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub repo: String,
    #[serde(rename = "checkoutPath", deserialize_with = "crate::wire::required")]
    pub checkout_path: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub project: Option<WorkspaceProjectDescriptorPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StartWorkspaceScriptResponseMessageType {
    #[default]
    #[serde(rename = "start_workspace_script_response")]
    StartWorkspaceScriptResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartWorkspaceScriptResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "scriptName")]
    pub script_name: String,
    #[serde(rename = "terminalId", deserialize_with = "crate::wire::required")]
    pub terminal_id: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptListResponseMessageType {
    #[default]
    #[serde(rename = "workspace.script.list.response")]
    WorkspaceScriptListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceScriptListResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(
        rename = "scriptName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub script_name: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub script: Option<Option<WorkspaceScriptPayload>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Vec<WorkspaceScriptPayload>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptStartResponseMessageType {
    #[default]
    #[serde(rename = "workspace.script.start.response")]
    WorkspaceScriptStartResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptStopResponseMessageType {
    #[default]
    #[serde(rename = "workspace.script.stop.response")]
    WorkspaceScriptStopResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptTunnelOpenResponseMessageType {
    #[default]
    #[serde(rename = "workspace.script.tunnel.open.response")]
    WorkspaceScriptTunnelOpenResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceScriptTunnelCloseResponseMessageType {
    #[default]
    #[serde(rename = "workspace.script.tunnel.close.response")]
    WorkspaceScriptTunnelCloseResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LegacyListAvailableEditorsResponseMessageType {
    #[default]
    #[serde(rename = "list_available_editors_response")]
    ListAvailableEditorsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyListAvailableEditorsResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub editors: Vec<LegacyListAvailableEditorsResponseMessagePayloadEditorsItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LegacyOpenInEditorResponseMessageType {
    #[default]
    #[serde(rename = "open_in_editor_response")]
    OpenInEditorResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyOpenInEditorResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchiveWorkspaceResponseMessageType {
    #[default]
    #[serde(rename = "archive_workspace_response")]
    ArchiveWorkspaceResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveWorkspaceResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "archivedAt", deserialize_with = "crate::wire::required")]
    pub archived_at: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "removedDirectory",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_directory: Option<bool>,
    #[serde(
        rename = "directoryLeftBehind",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub directory_left_behind: Option<ArchiveWorkspaceResponseMessagePayloadDirectoryLeftBehind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canceled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<WorkspaceArchiveWarning>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspaceArchiveWarningParamsValue {
    Text(String),
    Number(Number),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveWarningPlugin {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentResponseMessageType {
    #[default]
    #[serde(rename = "fetch_agent_response")]
    FetchAgentResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub project: Option<Option<ProjectPlacementPayload>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FetchAgentTimelineResponseMessageType {
    #[default]
    #[serde(rename = "fetch_agent_timeline_response")]
    FetchAgentTimelineResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentTimelineResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub agent: Option<AgentSnapshotPayload>,
    pub direction: FetchAgentTimelineResponseMessagePayloadDirection,
    pub projection: FetchAgentTimelineResponseMessagePayloadProjection,
    pub epoch: String,
    pub reset: bool,
    #[serde(rename = "staleCursor")]
    pub stale_cursor: bool,
    pub gap: bool,
    pub window: FetchAgentTimelineResponseMessagePayloadWindow,
    #[serde(rename = "startCursor", deserialize_with = "crate::wire::required")]
    pub start_cursor: Option<AgentTimelineCursor>,
    #[serde(rename = "endCursor", deserialize_with = "crate::wire::required")]
    pub end_cursor: Option<AgentTimelineCursor>,
    #[serde(rename = "hasOlder")]
    pub has_older: bool,
    #[serde(rename = "hasNewer")]
    pub has_newer: bool,
    #[serde(
        rename = "mergeWindow",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub merge_window: Option<bool>,
    pub entries: Vec<AgentTimelineEntryPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retirements: Option<Vec<AgentTimelineRetirement>>,
    #[serde(
        rename = "activeSegmentStartSeq",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub active_segment_start_seq: Option<i64>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineEntryPayloadSourceSeqRangesItem {
    #[serde(rename = "startSeq")]
    pub start_seq: i64,
    #[serde(rename = "endSeq")]
    pub end_seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTimelineEntryPayloadCollapsedItem {
    #[serde(rename = "assistant_merge")]
    AssistantMerge,
    #[serde(rename = "reasoning_merge")]
    ReasoningMerge,
    #[serde(rename = "tool_lifecycle")]
    ToolLifecycle,
    #[serde(rename = "identity")]
    Identity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineReplacementMessageType {
    #[default]
    #[serde(rename = "agent.timeline.replacement")]
    AgentTimelineReplacement,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineReplacementMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub epoch: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineRewindMessageType {
    #[default]
    #[serde(rename = "agent.timeline.rewind")]
    AgentTimelineRewind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineRewindMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub epoch: String,
    pub seq: i64,
    #[serde(rename = "retireFromSeq")]
    pub retire_from_seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineSearchResponseMessageType {
    #[default]
    #[serde(rename = "agent.timeline.search.response")]
    AgentTimelineSearchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineSearchResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub epoch: String,
    pub locations: Vec<AgentTimelineSearchResponseMessagePayloadLocationsItem>,
    #[serde(rename = "nextCursor", deserialize_with = "crate::wire::required")]
    pub next_cursor: Option<i64>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineListPromptsResponseMessageType {
    #[default]
    #[serde(rename = "agent.timeline.list_prompts.response")]
    AgentTimelineListPromptsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineListPromptsResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub epoch: String,
    pub prompts: Vec<AgentTimelineListPromptsResponseMessagePayloadPromptsItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentListResponseMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.list.response")]
    AgentProviderSubagentsListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentListResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    pub subagents: Vec<ProviderSubagentDescriptorPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderSubagentDescriptorPayloadStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "canceled")]
    Canceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentsArchiveResponseMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.archive.response")]
    AgentProviderSubagentsArchiveResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentsArchiveResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    pub archived: Vec<ProviderSubagentsArchiveResponseMessagePayloadArchivedItem>,
    #[serde(rename = "skippedIds")]
    pub skipped_ids: Vec<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentTimelineResponseMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.timeline.get.response")]
    AgentProviderSubagentsTimelineGetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentTimelineResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(rename = "subagentId")]
    pub subagent_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub provider: Option<String>,
    pub direction: ProviderSubagentTimelineResponseMessagePayloadDirection,
    pub epoch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<ProviderSubagentTimelineResponseMessagePayloadProjection>,
    #[serde(
        rename = "startCursor",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub start_cursor: Option<Option<AgentTimelineCursor>>,
    #[serde(
        rename = "endCursor",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub end_cursor: Option<Option<AgentTimelineCursor>>,
    pub reset: bool,
    #[serde(rename = "staleCursor")]
    pub stale_cursor: bool,
    pub gap: bool,
    pub window: ProviderSubagentTimelineResponseMessagePayloadWindow,
    #[serde(rename = "hasOlder")]
    pub has_older: bool,
    #[serde(rename = "hasNewer")]
    pub has_newer: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub descriptor: Option<Option<ProviderSubagentDescriptorPayload>>,
    pub rows: Vec<ProviderSubagentTimelineResponseMessagePayloadRowsItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentUpdateMessageType {
    #[default]
    #[serde(rename = "agent.provider_subagents.update")]
    AgentProviderSubagentsUpdate,
}

crate::wire::tagged_union! {
    pub enum ProviderSubagentUpdateMessagePayload by "kind" {
        Upsert(Box<ProviderSubagentUpdateMessagePayloadUpsert>) = "upsert",
        Timeline(Box<ProviderSubagentUpdateMessagePayloadTimeline>) = "timeline",
        Remove(Box<ProviderSubagentUpdateMessagePayloadRemove>) = "remove",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentBackgroundWorkListResponseMessageType {
    #[default]
    #[serde(rename = "agent.background_work.list.response")]
    AgentBackgroundWorkListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkListResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub items: Vec<AgentBackgroundWorkItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentBackgroundWorkStopResponseMessageType {
    #[default]
    #[serde(rename = "agent.background_work.stop.response")]
    AgentBackgroundWorkStopResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkStopResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "itemId")]
    pub item_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentBackgroundWorkUpdateMessageType {
    #[default]
    #[serde(rename = "agent.background_work.update")]
    AgentBackgroundWorkUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentBackgroundWorkUpdateMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub items: Vec<AgentBackgroundWorkItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueueSyncResponseMessageType {
    #[default]
    #[serde(rename = "agent.queue.sync.response")]
    AgentQueueSyncResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncResponseMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<AgentQueueSyncResponseMessagePayloadSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<AgentQueueSyncResponseMessagePayloadDelta>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncResponseMetaMode {
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "changes")]
    Changes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncResponseMetaReason {
    #[serde(rename = "no_cursor")]
    NoCursor,
    #[serde(rename = "epoch_changed")]
    EpochChanged,
    #[serde(rename = "cursor_expired")]
    CursorExpired,
    #[serde(rename = "changes_too_large")]
    ChangesTooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QueuedAgentMessagePayloadState {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "dispatching")]
    Dispatching,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessageSenderUser {
    pub kind: QueuedMessageSenderUserKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessageSenderAgentMessage {
    pub kind: QueuedMessageSenderAgentMessageKind,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "serverId", default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessageSenderAgentNotification {
    pub kind: QueuedMessageSenderAgentNotificationKind,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "serverId", default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub event: QueuedMessageSenderAgentNotificationEvent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessageSenderChangeRequestUpdate {
    pub kind: QueuedMessageSenderChangeRequestUpdateKind,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueueWithdrawResponseMessageType {
    #[default]
    #[serde(rename = "agent.queue.withdraw.response")]
    AgentQueueWithdrawResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueWithdrawResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "messageId")]
    pub message_id: String,
    pub withdrawn: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub item: Option<Option<QueuedAgentMessagePayload>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub reason: Option<Option<AgentQueueMissReason>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueuePromoteResponseMessageType {
    #[default]
    #[serde(rename = "agent.queue.promote.response")]
    AgentQueuePromoteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueuePromoteResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "messageId")]
    pub message_id: String,
    pub promoted: bool,
    #[serde(
        rename = "dispatchedIds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub dispatched_ids: Option<Vec<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub reason: Option<Option<AgentQueueMissReason>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentQueueUpdateMessageType {
    #[default]
    #[serde(rename = "agent.queue.update")]
    AgentQueueUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueUpdateMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub epoch: String,
    #[serde(rename = "prevSeq")]
    pub prev_seq: i64,
    pub seq: i64,
    pub event: AgentQueueSyncResponseMessagePayloadDelta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchivedWorkspaceHeadSyncResponseMessageType {
    #[default]
    #[serde(rename = "workspace.archive.sync.response")]
    WorkspaceArchiveSyncResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncResponseMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadItemAgentsItem {
    pub id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub title: Option<String>,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchivedWorkspaceHeadUpdateMessageType {
    #[default]
    #[serde(rename = "workspace.archive.update")]
    WorkspaceArchiveUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadUpdateMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub epoch: String,
    #[serde(rename = "prevSeq")]
    pub prev_seq: i64,
    pub seq: i64,
    pub event: ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchivedAgentHeadSyncResponseMessageType {
    #[default]
    #[serde(rename = "agent.archive.sync.response")]
    AgentArchiveSyncResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncResponseMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ArchivedAgentHeadSyncResponseMessagePayloadSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<ArchivedAgentHeadSyncResponseMessagePayloadDelta>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ArchivedAgentHeadUpdateMessageType {
    #[default]
    #[serde(rename = "agent.archive.update")]
    AgentArchiveUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadUpdateMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub epoch: String,
    #[serde(rename = "prevSeq")]
    pub prev_seq: i64,
    pub seq: i64,
    pub event: ArchivedAgentHeadSyncResponseMessagePayloadDelta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentTimelineSubscriptionResponseMessageType {
    #[default]
    #[serde(rename = "agent.timeline.set_subscription.response")]
    AgentTimelineSetSubscriptionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentTimelineSubscriptionResponseMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentIds")]
    pub agent_ids: Vec<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timelines: Option<IndexMap<String, TimelineFreshness>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<IndexMap<String, AgentSnapshotPayload>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentAttentionRequiredMessageType {
    #[default]
    #[serde(rename = "agent_attention_required")]
    AgentAttentionRequired,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentAttentionRequiredMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub reason: AgentAttentionRequiredMessagePayloadReason,
    pub timestamp: String,
    #[serde(rename = "shouldNotify")]
    pub should_notify: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification: Option<AgentAttentionRequiredMessagePayloadNotification>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentForkContextResponseMessageType {
    #[default]
    #[serde(rename = "agent.fork_context.response")]
    AgentForkContextResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentForkContextResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub attachment: Option<AgentAttachmentText>,
    #[serde(rename = "itemCount")]
    pub item_count: i64,
    #[serde(
        rename = "boundaryMessageId",
        deserialize_with = "crate::wire::required"
    )]
    pub boundary_message_id: Option<String>,
    #[serde(
        rename = "boundaryCursor",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub boundary_cursor: Option<Option<AgentTimelineCursor>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CancelAgentResponseMessageType {
    #[default]
    #[serde(rename = "cancel_agent_response")]
    CancelAgentResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelAgentResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ClearAgentAttentionResponseMessageType {
    #[default]
    #[serde(rename = "clear_agent_attention_response")]
    ClearAgentAttentionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClearAgentAttentionResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: ClearAgentAttentionResponseMessagePayloadAgentId,
    pub agents: Vec<AgentSnapshotPayload>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceCreateResponseType {
    #[default]
    #[serde(rename = "workspace.create.response")]
    WorkspaceCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreateResponsePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creation: Option<CreationSnapshot>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub workspace: Option<CreationSnapshotWorkspace>,
    #[serde(rename = "setupTerminalId", deserialize_with = "crate::wire::required")]
    pub setup_terminal_id: Option<String>,
    #[serde(
        rename = "setupSkippedReason",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub setup_skipped_reason: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "errorCode", default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotKind {
    #[serde(rename = "workspace")]
    Workspace,
    #[serde(rename = "agent")]
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotPhase {
    #[serde(rename = "accepted")]
    Accepted,
    #[serde(rename = "workspace_ready")]
    WorkspaceReady,
    #[serde(rename = "agent_ready")]
    AgentReady,
    #[serde(rename = "prompt_started")]
    PromptStarted,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspace {
    #[serde(
        rename = "parentWorkspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub parent_workspace_id: Option<String>,
    pub id: String,
    #[serde(rename = "projectId", deserialize_with = "crate::wire::required")]
    pub project_id: Option<String>,
    #[serde(
        rename = "projectDisplayName",
        deserialize_with = "crate::wire::required"
    )]
    pub project_display_name: Option<String>,
    #[serde(
        rename = "projectCustomName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub project_custom_name: Option<Option<String>>,
    #[serde(
        rename = "projectCustomIconRevision",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub project_custom_icon_revision: Option<Option<String>>,
    #[serde(rename = "projectRootPath", deserialize_with = "crate::wire::required")]
    pub project_root_path: Option<String>,
    #[serde(
        rename = "workspaceDirectory",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_directory: Option<String>,
    #[serde(
        rename = "setupStatus",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub setup_status: Option<Option<CreationSnapshotWorkspaceSetupStatus>>,
    #[serde(
        rename = "worktreeSlug",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_slug: Option<String>,
    #[serde(rename = "projectKind", deserialize_with = "crate::wire::required")]
    pub project_kind: Option<CreationSnapshotWorkspaceProjectKind>,
    #[serde(rename = "workspaceKind")]
    pub workspace_kind: CreationSnapshotWorkspaceWorkspaceKind,
    pub name: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub branch: Option<Option<String>>,
    #[serde(
        rename = "baseBranch",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_branch: Option<Option<String>>,
    #[serde(
        rename = "pinnedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pinned_at: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "archivingAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub archiving_at: Option<Option<String>>,
    pub status: CreationSnapshotWorkspaceStatus,
    #[serde(rename = "waitingOn", default, skip_serializing_if = "Option::is_none")]
    pub waiting_on: Option<i64>,
    #[serde(
        rename = "heartbeatCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub heartbeat_count: Option<i64>,
    #[serde(
        rename = "statusEnteredAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub status_entered_at: Option<Option<String>>,
    #[serde(rename = "activityAt", deserialize_with = "crate::wire::required")]
    pub activity_at: Option<String>,
    #[serde(rename = "createdAt", default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(rename = "updatedAt", default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(
        rename = "lastUserMessageAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub last_user_message_at: Option<Option<String>>,
    #[serde(
        rename = "diffStat",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub diff_stat: Option<Option<CreationSnapshotWorkspaceDiffStat>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Vec<WorkspaceScriptPayload>>,
    #[serde(
        rename = "gitRuntime",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub git_runtime: Option<Option<CreationSnapshotWorkspaceGitRuntime>>,
    #[serde(
        rename = "githubRuntime",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub github_runtime: Option<Option<CreationSnapshotWorkspaceGithubRuntime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    #[serde(rename = "forgeWeb", default, skip_serializing_if = "Option::is_none")]
    pub forge_web: Option<ForgeWeb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectPlacementPayload>,
    #[serde(rename = "syncSeq", default, skip_serializing_if = "Option::is_none")]
    pub sync_seq: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotFailedStage {
    #[serde(rename = "workspace")]
    Workspace,
    #[serde(rename = "agent")]
    Agent,
    #[serde(rename = "prompt")]
    Prompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentCreateResponseType {
    #[default]
    #[serde(rename = "agent.create.response")]
    AgentCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentCreateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creation: Option<CreationSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceCreationUpdateType {
    #[default]
    #[serde(rename = "workspace.create.update")]
    WorkspaceCreateUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreationUpdatePayload {
    pub kind: CreationSnapshotKind,
    #[serde(rename = "idempotencyKey")]
    pub idempotency_key: String,
    pub revision: i64,
    pub phase: CreationSnapshotPhase,
    #[serde(rename = "workspaceId", deserialize_with = "crate::wire::required")]
    pub workspace_id: Option<String>,
    #[serde(rename = "agentId", deserialize_with = "crate::wire::required")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<CreationSnapshotWorkspace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "setupSkippedReason",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub setup_skipped_reason: Option<String>,
    #[serde(rename = "errorCode", default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(
        rename = "failedStage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub failed_stage: Option<CreationSnapshotFailedStage>,
    #[serde(
        rename = "outcomeUnknown",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub outcome_unknown: Option<bool>,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentCreationUpdateType {
    #[default]
    #[serde(rename = "agent.create.update")]
    AgentCreateUpdate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreationSubscribeResponseType {
    #[default]
    #[serde(rename = "creation.subscribe.response")]
    CreationSubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSubscribeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub snapshot: Option<CreationSnapshot>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceClearAttentionResponseType {
    #[default]
    #[serde(rename = "workspace.clear_attention.response")]
    WorkspaceClearAttentionResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceClearAttentionResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: WorkspaceClearAttentionResponsePayloadWorkspaceId,
    #[serde(rename = "clearedAgentIds")]
    pub cleared_agent_ids: Vec<String>,
    pub results: Vec<WorkspaceClearAttentionResponsePayloadResultsItem>,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceMarkUnreadResponseType {
    #[default]
    #[serde(rename = "workspace.mark_unread.response")]
    WorkspaceMarkUnreadResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMarkUnreadResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "markedAgentId", deserialize_with = "crate::wire::required")]
    pub marked_agent_id: Option<String>,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SendAgentMessageResponseMessageType {
    #[default]
    #[serde(rename = "send_agent_message_response")]
    SendAgentMessageResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendAgentMessageResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub accepted: bool,
    #[serde(
        rename = "deliveryStatus",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub delivery_status: Option<SendAgentMessageResponseMessagePayloadDeliveryStatus>,
    #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(
        rename = "activeTurnBehavior",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub active_turn_behavior: Option<AgentActiveTurnBehavior>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentProviderSwitchResponseMessageType {
    #[default]
    #[serde(rename = "agent.provider.switch.response")]
    AgentProviderSwitchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentProviderSwitchResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSnapshotPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "deliveryStatus",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub delivery_status: Option<AgentProviderSwitchResponseMessagePayloadDeliveryStatus>,
    #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetVoiceModeResponseMessageType {
    #[default]
    #[serde(rename = "set_voice_mode_response")]
    SetVoiceModeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetVoiceModeResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub enabled: bool,
    #[serde(rename = "agentId", deserialize_with = "crate::wire::required")]
    pub agent_id: Option<String>,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        rename = "reasonCode",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub reason_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(
        rename = "missingModelIds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub missing_model_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonGetStatusResponseType {
    #[default]
    #[serde(rename = "daemon.get_status.response")]
    DaemonGetStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub version: Option<Option<String>>,
    pub pid: Number,
    #[serde(rename = "nodePath")]
    pub node_path: String,
    #[serde(
        rename = "startedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub started_at: Option<Option<String>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub listen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<DaemonGetStatusResponsePayloadTailscale>,
    #[serde(
        rename = "extraListeners",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub extra_listeners: Option<Vec<DaemonGetStatusResponsePayloadExtraListenersItem>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub relay: Option<Option<DaemonGetStatusResponsePayloadRelay>>,
    pub providers: Vec<DaemonGetStatusResponsePayloadProvidersItem>,
    #[serde(
        rename = "terminalCleanupUnconfirmed",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminal_cleanup_unconfirmed:
        Option<Vec<DaemonGetStatusResponsePayloadTerminalCleanupUnconfirmedItem>>,
    #[serde(
        rename = "terminalsUnavailable",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub terminals_unavailable: Option<String>,
    #[serde(
        rename = "passwordConfigured",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub password_configured: Option<bool>,
    #[serde(
        rename = "passwordManagedByEnv",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub password_managed_by_env: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonTailscaleSetResponseType {
    #[default]
    #[serde(rename = "daemon.tailscale.set.response")]
    DaemonTailscaleSetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonTailscaleSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "confirmationRequired")]
    pub confirmation_required: bool,
    pub tailscale: DaemonGetStatusResponsePayloadTailscale,
    #[serde(rename = "extraListeners")]
    pub extra_listeners: Vec<DaemonGetStatusResponsePayloadExtraListenersItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonGetPairingOfferResponseType {
    #[default]
    #[serde(rename = "daemon.get_pairing_offer.response")]
    DaemonGetPairingOfferResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetPairingOfferResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub qr: Option<Option<String>>,
    #[serde(rename = "relayEnabled")]
    pub relay_enabled: bool,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonConfigReloadResponseType {
    #[default]
    #[serde(rename = "daemon.config.reload.response")]
    DaemonConfigReloadResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonConfigReloadResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "appliedPaths")]
    pub applied_paths: Vec<String>,
    #[serde(rename = "restartRequiredPaths")]
    pub restart_required_paths: Vec<String>,
    #[serde(rename = "overrideControlledPaths")]
    pub override_controlled_paths: Vec<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonAuthPasswordSetResponseType {
    #[default]
    #[serde(rename = "daemon.auth.password.set.response")]
    DaemonAuthPasswordSetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonAuthPasswordSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "passwordConfigured")]
    pub password_configured: bool,
    #[serde(rename = "disconnectedSessionCount")]
    pub disconnected_session_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonConnectResponseType {
    #[default]
    #[serde(rename = "hub.management.daemon.connect.response")]
    HubManagementDaemonConnectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonConnectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: HubRelationshipStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HubRelationshipStatusState {
    #[serde(rename = "not_connected")]
    NotConnected,
    #[serde(rename = "connecting")]
    Connecting,
    #[serde(rename = "connected")]
    Connected,
    #[serde(rename = "reconnecting")]
    Reconnecting,
    #[serde(rename = "disconnecting")]
    Disconnecting,
    #[serde(rename = "revoked")]
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonGetStatusResponseType {
    #[default]
    #[serde(rename = "hub.management.daemon.get_status.response")]
    HubManagementDaemonGetStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonGetStatusResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: HubRelationshipStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonDisconnectResponseType {
    #[default]
    #[serde(rename = "hub.management.daemon.disconnect.response")]
    HubManagementDaemonDisconnectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonDisconnectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: HubRelationshipStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubManagementDaemonPermissionsUpdateResponseType {
    #[default]
    #[serde(rename = "hub.management.daemon.permissions.update.response")]
    HubManagementDaemonPermissionsUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubManagementDaemonPermissionsUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: HubRelationshipStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiagnosticsResponseType {
    #[default]
    #[serde(rename = "diagnostics.response")]
    DiagnosticsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticsResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub diagnostic: String,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GetDaemonConfigResponseMessageType {
    #[default]
    #[serde(rename = "get_daemon_config_response")]
    GetDaemonConfigResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetDaemonConfigResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub config: MutableDaemonConfig,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigRelay {
    pub enabled: bool,
    #[serde(
        rename = "requireProtectedSecurity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub require_protected_security: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigMcp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(rename = "injectIntoAgents")]
    pub inject_into_agents: bool,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MutableDaemonConfigHostnames {
    True(True),
    List(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigCors {
    #[serde(rename = "allowedOrigins")]
    pub allowed_origins: Vec<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MutableDaemonConfigTrustedProxies {
    True(True),
    List(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigGit {
    #[serde(rename = "maxProcessesPerSecond")]
    pub max_processes_per_second: i64,
    #[serde(rename = "maxProcessConcurrency")]
    pub max_process_concurrency: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigApp {
    #[serde(rename = "baseUrl")]
    pub base_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigUsage {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigBrowserTools {
    /// Paseo reads a missing value as `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigProvidersValue {
    #[serde(
        rename = "paseoTools",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub paseo_tools: Option<ProviderPaseoToolsPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        rename = "additionalModels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub additional_models: Option<Vec<MutableDaemonConfigPatchProvidersValueAdditionalModelsItem>>,
    #[serde(
        rename = "shownModels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub shown_models: Option<Vec<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigMetadataGeneration {
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<MutableDaemonConfigPatchMetadataGenerationProvidersItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigSkills {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<AgentSkillSelection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsDictation {
    pub enabled: bool,
    pub stt: SpeechSttSettings,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsVoiceMode {
    pub enabled: bool,
    pub stt: SpeechSttSettings,
    pub tts: SpeechTtsSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm: Option<SpeechSettingsVoiceModeLlm>,
    #[serde(
        rename = "turnDetection",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub turn_detection: Option<SpeechSettingsVoiceModeTurnDetection>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSttSettingsLocal {
    pub provider: SpeechSttSettingsLocalProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSttSettingsOpenai {
    pub provider: SpeechSttSettingsOpenaiProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "hasApiKey")]
    pub has_api_key: bool,
    #[serde(rename = "baseUrl", default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(
        rename = "confidenceThreshold",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub confidence_threshold: Option<Number>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSttSettingsOption {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechTtsSettingsLocal {
    pub provider: SpeechTtsSettingsLocalProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "speakerId", default, skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Number>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechTtsSettingsOpenai {
    pub provider: SpeechTtsSettingsOpenaiProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "hasApiKey")]
    pub has_api_key: bool,
    #[serde(rename = "baseUrl", default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechTtsSettingsOption {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetDaemonConfigResponseMessageType {
    #[default]
    #[serde(rename = "set_daemon_config_response")]
    SetDaemonConfigResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetDaemonConfigResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub config: MutableDaemonConfig,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ReadProjectConfigResponseMessageType {
    #[default]
    #[serde(rename = "read_project_config_response")]
    ReadProjectConfigResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ReadProjectConfigResponseMessagePayload {
    Option(Box<ReadProjectConfigResponseMessagePayloadOption>),
    Option_(Box<ReadProjectConfigResponseMessagePayloadOption2>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfigRpcErrorProjectNotFound {
    pub code: ProjectConfigRpcErrorProjectNotFoundCode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfigRpcErrorInvalidProjectConfig {
    pub code: ProjectConfigRpcErrorInvalidProjectConfigCode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfigRpcErrorStaleProjectConfig {
    pub code: ProjectConfigRpcErrorStaleProjectConfigCode,
    #[serde(rename = "currentRevision", deserialize_with = "crate::wire::required")]
    pub current_revision: Option<PaseoConfigRevision>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfigRpcErrorWriteFailed {
    pub code: ProjectConfigRpcErrorWriteFailedCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WriteProjectConfigResponseMessageType {
    #[default]
    #[serde(rename = "write_project_config_response")]
    WriteProjectConfigResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WriteProjectConfigResponseMessagePayload {
    Option(Box<WriteProjectConfigResponseMessagePayloadOption>),
    Option_(Box<WriteProjectConfigResponseMessagePayloadOption2>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModeResponseMessageType {
    #[default]
    #[serde(rename = "set_agent_mode_response")]
    SetAgentModeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModeResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub notice: Option<Option<SetAgentModeResponseMessagePayloadNotice>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModelResponseMessageType {
    #[default]
    #[serde(rename = "set_agent_model_response")]
    SetAgentModelResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentThinkingResponseMessageType {
    #[default]
    #[serde(rename = "set_agent_thinking_response")]
    SetAgentThinkingResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentFeatureResponseMessageType {
    #[default]
    #[serde(rename = "set_agent_feature_response")]
    SetAgentFeatureResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentConfigApplyResponseMessageType {
    #[default]
    #[serde(rename = "agent.config.apply.response")]
    AgentConfigApplyResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentDetachResponseMessageType {
    #[default]
    #[serde(rename = "agent.detach.response")]
    AgentDetachResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentRewindResponseMessageType {
    #[default]
    #[serde(rename = "agent.rewind.response")]
    AgentRewindResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRewindResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub ok: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UpdateAgentResponseMessageType {
    #[default]
    #[serde(rename = "update_agent_response")]
    UpdateAgentResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectRenameResponseType {
    #[default]
    #[serde(rename = "project.rename.response")]
    ProjectRenameResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconSetResponseType {
    #[default]
    #[serde(rename = "project.icon.set.response")]
    ProjectIconSetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectRemoveResponseType {
    #[default]
    #[serde(rename = "project.remove.response")]
    ProjectRemoveResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceTitleSetResponseType {
    #[default]
    #[serde(rename = "workspace.title.set.response")]
    WorkspaceTitleSetResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentMetadataUpdateResponseType {
    #[default]
    #[serde(rename = "agent.metadata.update.response")]
    AgentMetadataUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMetadataUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceMetadataUpdateResponseType {
    #[default]
    #[serde(rename = "workspace.metadata.update.response")]
    WorkspaceMetadataUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMetadataUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspacePinSetResponseType {
    #[default]
    #[serde(rename = "workspace.pin.set.response")]
    WorkspacePinSetResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceBaseBranchSetResponseType {
    #[default]
    #[serde(rename = "workspace.base_branch.set.response")]
    WorkspaceBaseBranchSetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceBaseBranchSetResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub accepted: bool,
    #[serde(rename = "baseRef", deserialize_with = "crate::wire::required")]
    pub base_ref: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceRecoveryInspectResponseType {
    #[default]
    #[serde(rename = "workspace.recovery.inspect.response")]
    WorkspaceRecoveryInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub state: WorkspaceRecoveryState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryStateRecoverable {
    pub kind: WorkspaceRecoveryStateRecoverableKind,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "workspaceName")]
    pub workspace_name: String,
    pub action: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryStateUnavailable {
    pub kind: WorkspaceRecoveryStateUnavailableKind,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub reason: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceRecoveryRestoreResponseType {
    #[default]
    #[serde(rename = "workspace.recovery.restore.response")]
    WorkspaceRecoveryRestoreResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRecoveryRestoreResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceArchiveListResponseType {
    #[default]
    #[serde(rename = "workspace.archive.list.response")]
    WorkspaceArchiveListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub workspaces: Vec<ArchivedWorkspacePayload>,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceArchiveUndoResponseType {
    #[default]
    #[serde(rename = "workspace.archive.undo.response")]
    WorkspaceArchiveUndoResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveUndoResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub accepted: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceArchiveInspectResponseType {
    #[default]
    #[serde(rename = "workspace.archive.inspect.response")]
    WorkspaceArchiveInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub results: Vec<WorkspaceArchiveInspectResponsePayloadResultsItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WaitForFinishResponseMessageType {
    #[default]
    #[serde(rename = "wait_for_finish_response")]
    WaitForFinishResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaitForFinishResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub status: WaitForFinishResponseMessagePayloadStatus,
    #[serde(deserialize_with = "crate::wire::required")]
    pub r#final: Option<AgentSnapshotPayload>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "lastMessage", deserialize_with = "crate::wire::required")]
    pub last_message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestMessageType {
    #[default]
    #[serde(rename = "agent_permission_request")]
    AgentPermissionRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub request: AgentPermissionRequestPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionResolvedMessageType {
    #[default]
    #[serde(rename = "agent_permission_resolved")]
    AgentPermissionResolved,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionResolvedMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub resolution: AgentPermissionResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentDeletedMessageType {
    #[default]
    #[serde(rename = "agent_deleted")]
    AgentDeleted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentDeletedMessagePayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentArchivedMessageType {
    #[default]
    #[serde(rename = "agent_archived")]
    AgentArchived,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentArchivedMessagePayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentUnarchiveResponseMessageType {
    #[default]
    #[serde(rename = "agent.unarchive.response")]
    AgentUnarchiveResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUnarchiveResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CloseItemsResponseType {
    #[default]
    #[serde(rename = "close_items_response")]
    CloseItemsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloseItemsResponsePayload {
    pub agents: Vec<CloseItemsResponsePayloadAgentsItem>,
    #[serde(
        rename = "failedAgents",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub failed_agents: Option<Vec<CloseItemsResponsePayloadFailedAgentsItem>>,
    pub terminals: Vec<CloseItemsResponsePayloadTerminalsItem>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffSubscribeResponseType {
    #[default]
    #[serde(rename = "diff.subscribe.response")]
    DiffSubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffSubscribeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub slot: i64,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<DiffError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiffErrorCode {
    #[serde(rename = "NOT_GIT_REPO")]
    NOTGITREPO,
    #[serde(rename = "REF_NOT_FOUND")]
    REFNOTFOUND,
    #[serde(rename = "INVALID_COMPARE")]
    INVALIDCOMPARE,
    #[serde(rename = "TOO_MANY_SUBSCRIPTIONS")]
    TOOMANYSUBSCRIPTIONS,
    #[serde(rename = "UNKNOWN")]
    UNKNOWN,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutStatusResponseType {
    #[default]
    #[serde(rename = "checkout_status_response")]
    CheckoutStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CheckoutStatusResponsePayload {
    Option(Box<CheckoutStatusResponsePayloadOption>),
    Option_(Box<CheckoutStatusResponsePayloadOption2>),
    Option__(Box<CheckoutStatusResponsePayloadOption3>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutStatusUpdateType {
    #[default]
    #[serde(rename = "checkout_status_update")]
    CheckoutStatusUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusUpdatePayload {
    #[serde(flatten)]
    pub main: CheckoutStatusUpdatePayloadMain,
    #[serde(flatten)]
    pub more: CheckoutStatusUpdatePayloadMore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutPrStatusMergeable {
    #[serde(rename = "MERGEABLE")]
    MERGEABLE,
    #[serde(rename = "CONFLICTING")]
    CONFLICTING,
    #[serde(rename = "UNKNOWN")]
    UNKNOWN,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusChecksItem {
    pub name: String,
    pub status: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    #[serde(
        rename = "checkRunId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub check_run_id: Option<Number>,
    #[serde(
        rename = "workflowRunId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workflow_run_id: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traits: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusGithub {
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "mergeStateStatus",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub merge_state_status: Option<Option<String>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "autoMergeRequest",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub auto_merge_request: Option<Option<CheckoutPrStatusGithubAutoMergeRequest>>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "viewerCanEnableAutoMerge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub viewer_can_enable_auto_merge: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "viewerCanDisableAutoMerge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub viewer_can_disable_auto_merge: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "viewerCanMergeAsAdmin",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub viewer_can_merge_as_admin: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "viewerCanUpdateBranch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub viewer_can_update_branch: Option<bool>,
    /// Paseo reads a missing value as `{"autoMergeAllowed":false,"mergeCommitAllowed":false,"squashMergeAllowed":false,"rebaseMergeAllowed":false,"viewerDefaultMergeMethod":null}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<CheckoutPrStatusGithubRepository>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "isMergeQueueEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_merge_queue_enabled: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "isInMergeQueue",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_in_merge_queue: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutDiffGetResponseType {
    #[default]
    #[serde(rename = "checkout.diff.get.response")]
    CheckoutDiffGetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponsePayload {
    pub cwd: String,
    pub files: Vec<CheckoutDiffGetResponsePayloadFilesItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(
        rename = "diffTooLarge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub diff_too_large: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscribeCheckoutDiffResponseType {
    #[default]
    #[serde(rename = "subscribe_checkout_diff_response")]
    SubscribeCheckoutDiffResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeCheckoutDiffResponsePayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub cwd: String,
    pub files: Vec<CheckoutDiffGetResponsePayloadFilesItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(
        rename = "diffTooLarge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub diff_too_large: Option<bool>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutDiffUpdateType {
    #[default]
    #[serde(rename = "checkout_diff_update")]
    CheckoutDiffUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffUpdatePayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub cwd: String,
    pub files: Vec<CheckoutDiffGetResponsePayloadFilesItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(
        rename = "diffTooLarge",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub diff_too_large: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutCommitResponseType {
    #[default]
    #[serde(rename = "checkout_commit_response")]
    CheckoutCommitResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutMergeResponseType {
    #[default]
    #[serde(rename = "checkout_merge_response")]
    CheckoutMergeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutMergeResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutMergeFromBaseResponseType {
    #[default]
    #[serde(rename = "checkout_merge_from_base_response")]
    CheckoutMergeFromBaseResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutMergeFromBaseResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPullResponseType {
    #[default]
    #[serde(rename = "checkout_pull_response")]
    CheckoutPullResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPullResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPushResponseType {
    #[default]
    #[serde(rename = "checkout_push_response")]
    CheckoutPushResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPushResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutRefreshResponseType {
    #[default]
    #[serde(rename = "checkout.refresh.response")]
    CheckoutRefreshResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRefreshResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutDiscardChangesResponseType {
    #[default]
    #[serde(rename = "checkout.discard_changes.response")]
    CheckoutDiscardChangesResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiscardChangesResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPrCreateResponseType {
    #[default]
    #[serde(rename = "checkout_pr_create_response")]
    CheckoutPrCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrCreateResponsePayload {
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub url: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub number: Option<Number>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPrMergeResponseType {
    #[default]
    #[serde(rename = "checkout_pr_merge_response")]
    CheckoutPrMergeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrMergeResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutForgeSetAutoMergeResponseType {
    #[default]
    #[serde(rename = "checkout.forge.set_auto_merge.response")]
    CheckoutForgeSetAutoMergeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutForgeSetAutoMergeResponsePayload {
    pub cwd: String,
    pub enabled: bool,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutGithubSetAutoMergeResponseType {
    #[default]
    #[serde(rename = "checkout.github.set_auto_merge.response")]
    CheckoutGithubSetAutoMergeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutGithubSetAutoMergeResponsePayload {
    pub cwd: String,
    pub enabled: bool,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutCommitsListResponseType {
    #[default]
    #[serde(rename = "checkout.commits.list.response")]
    CheckoutCommitsListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitsListResponsePayload {
    pub cwd: String,
    #[serde(rename = "baseRef", deserialize_with = "crate::wire::required")]
    pub base_ref: Option<String>,
    pub commits: Vec<CheckoutCommitsListResponsePayloadCommitsItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutWorktreesListResponseType {
    #[default]
    #[serde(rename = "checkout.worktrees.list.response")]
    CheckoutWorktreesListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutWorktreesListResponsePayload {
    pub cwd: String,
    pub worktrees: Vec<CheckoutWorktree>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutCommitFileDiffResponseType {
    #[default]
    #[serde(rename = "checkout.commits.file_diff.response")]
    CheckoutCommitsFileDiffResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitFileDiffResponsePayload {
    pub cwd: String,
    pub sha: String,
    pub path: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub file: Option<CheckoutDiffGetResponsePayloadFilesItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutForgeGetCheckDetailsResponseType {
    #[default]
    #[serde(rename = "checkout.forge.get_check_details.response")]
    CheckoutForgeGetCheckDetailsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutForgeGetCheckDetailsResponsePayload {
    pub cwd: String,
    pub success: bool,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub details: Option<Option<CheckoutCheckDetails>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetailsOutput {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub summary: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub text: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetailsAnnotationsItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "startLine", default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<Number>,
    #[serde(rename = "endLine", default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<Number>,
    #[serde(
        rename = "annotationLevel",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub annotation_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        rename = "rawDetails",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub raw_details: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetailsFailedJobsItem {
    #[serde(rename = "jobId")]
    pub job_id: Number,
    pub name: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub status: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub conclusion: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub url: Option<Option<String>>,
    #[serde(rename = "logTail", default, skip_serializing_if = "Option::is_none")]
    pub log_tail: Option<String>,
    #[serde(
        rename = "logTruncated",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub log_truncated: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetailsPipeline {
    pub id: Number,
    pub status: String,
    #[serde(rename = "rawStatus", default, skip_serializing_if = "Option::is_none")]
    pub raw_status: Option<String>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub url: Option<Option<String>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub r#ref: Option<Option<String>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub sha: Option<Option<String>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages: Option<Vec<CheckoutCheckDetailsPipelineStagesItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutGithubGetCheckDetailsResponseType {
    #[default]
    #[serde(rename = "checkout.github.get_check_details.response")]
    CheckoutGithubGetCheckDetailsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutGithubGetCheckDetailsResponsePayload {
    pub cwd: String,
    pub success: bool,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub details: Option<Option<CheckoutCheckDetails>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutPrStatusResponseType {
    #[default]
    #[serde(rename = "checkout_pr_status_response")]
    CheckoutPrStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusResponsePayload {
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub status: Option<CheckoutPrStatus>,
    #[serde(rename = "githubFeaturesEnabled")]
    pub github_features_enabled: bool,
    #[serde(
        rename = "authState",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub auth_state: Option<Value>,
    /// Paseo reads a missing value as `"github"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineResponseType {
    #[default]
    #[serde(rename = "pull_request_timeline_response")]
    PullRequestTimelineResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayload {
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "prNumber",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pr_number: Option<Option<Number>>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<PullRequestTimelineResponsePayloadItemsItem>>,
    /// Paseo reads a missing value as `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<PullRequestTimelineResponsePayloadError>>,
    /// Paseo reads a missing value as `""`.
    #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Paseo reads a missing value as `true`.
    #[serde(
        rename = "githubFeaturesEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub github_features_enabled: Option<bool>,
    #[serde(
        rename = "authState",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub auth_state: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutSwitchBranchResponseType {
    #[default]
    #[serde(rename = "checkout_switch_branch_response")]
    CheckoutSwitchBranchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutSwitchBranchResponsePayload {
    pub cwd: String,
    pub success: bool,
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<CheckoutSwitchBranchResponsePayloadSource>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CheckoutRenameBranchResponseType {
    #[default]
    #[serde(rename = "checkout.rename_branch.response")]
    CheckoutRenameBranchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRenameBranchResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub success: bool,
    pub cwd: String,
    #[serde(rename = "currentBranch", deserialize_with = "crate::wire::required")]
    pub current_branch: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StashSaveResponseType {
    #[default]
    #[serde(rename = "stash_save_response")]
    StashSaveResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashSaveResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StashPopResponseType {
    #[default]
    #[serde(rename = "stash_pop_response")]
    StashPopResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashPopResponsePayload {
    pub cwd: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StashListResponseType {
    #[default]
    #[serde(rename = "stash_list_response")]
    StashListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashListResponsePayload {
    pub cwd: String,
    pub entries: Vec<StashListResponsePayloadEntriesItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ValidateBranchResponseType {
    #[default]
    #[serde(rename = "validate_branch_response")]
    ValidateBranchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidateBranchResponsePayload {
    pub exists: bool,
    #[serde(rename = "resolvedRef", deserialize_with = "crate::wire::required")]
    pub resolved_ref: Option<String>,
    #[serde(rename = "isRemote")]
    pub is_remote: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BranchSuggestionsResponseType {
    #[default]
    #[serde(rename = "branch_suggestions_response")]
    BranchSuggestionsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchSuggestionsResponsePayload {
    pub branches: Vec<String>,
    #[serde(
        rename = "branchDetails",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub branch_details: Option<Vec<BranchSuggestionsResponsePayloadBranchDetailsItem>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ForgeSearchResponseType {
    #[default]
    #[serde(rename = "forge.search.response")]
    ForgeSearchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeSearchResponsePayload {
    pub items: Vec<Value>,
    #[serde(
        rename = "authState",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub auth_state: Option<Value>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GitHubSearchResponseType {
    #[default]
    #[serde(rename = "github_search_response")]
    GithubSearchResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitHubSearchResponsePayload {
    pub items: Vec<Value>,
    #[serde(
        rename = "featuresEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub features_enabled: Option<bool>,
    #[serde(
        rename = "authState",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub auth_state: Option<Value>,
    #[serde(
        rename = "githubFeaturesEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub github_features_enabled: Option<bool>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DirectorySuggestionsResponseType {
    #[default]
    #[serde(rename = "directory_suggestions_response")]
    DirectorySuggestionsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectorySuggestionsResponsePayload {
    pub directories: Vec<String>,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<DirectorySuggestionsResponsePayloadEntriesItem>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PaseoWorktreeListResponseType {
    #[default]
    #[serde(rename = "paseo_worktree_list_response")]
    PaseoWorktreeListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeListResponsePayload {
    pub worktrees: Vec<PaseoWorktreeListResponsePayloadWorktreesItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PaseoWorktreeArchiveResponseType {
    #[default]
    #[serde(rename = "paseo_worktree_archive_response")]
    PaseoWorktreeArchiveResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeArchiveResponsePayload {
    pub success: bool,
    #[serde(
        rename = "removedAgents",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_agents: Option<Vec<String>>,
    #[serde(
        rename = "removedDirectory",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_directory: Option<bool>,
    #[serde(
        rename = "directoryLeftBehind",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub directory_left_behind: Option<PaseoWorktreeArchiveResponsePayloadDirectoryLeftBehind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<WorkspaceArchiveWarning>>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreatePaseoWorktreeResponseType {
    #[default]
    #[serde(rename = "create_paseo_worktree_response")]
    CreatePaseoWorktreeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreatePaseoWorktreeResponsePayload {
    #[serde(deserialize_with = "crate::wire::required")]
    pub workspace: Option<CreationSnapshotWorkspace>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "errorCode", default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(rename = "setupTerminalId", deserialize_with = "crate::wire::required")]
    pub setup_terminal_id: Option<String>,
    #[serde(
        rename = "setupSkippedReason",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub setup_skipped_reason: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileExplorerResponseType {
    #[default]
    #[serde(rename = "file_explorer_response")]
    FileExplorerResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileExplorerResponsePayload {
    pub cwd: String,
    pub path: String,
    pub mode: FileExplorerResponsePayloadMode,
    #[serde(deserialize_with = "crate::wire::required")]
    pub directory: Option<FileExplorerResponsePayloadDirectory>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub file: Option<FileExplorerResponsePayloadFile>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "notModified",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub not_modified: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(
        rename = "modifiedAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub modified_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Number>,
    #[serde(rename = "mimeType", default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FileExplorerResponsePayloadKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileSubscribeResponseType {
    #[default]
    #[serde(rename = "fs.file.subscribe.response")]
    FsFileSubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileSubscribeResponsePayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub initial: FileVersion,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileVersionReady {
    pub status: FileVersionReadyStatus,
    pub cwd: String,
    pub path: String,
    pub size: i64,
    #[serde(rename = "modifiedAt")]
    pub modified_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FileVersionReadyKind>,
    #[serde(rename = "mimeType", default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileVersionMissing {
    pub status: FileVersionMissingStatus,
    pub cwd: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileVersionError {
    pub status: FileVersionErrorStatus,
    pub cwd: String,
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileUnsubscribeResponseType {
    #[default]
    #[serde(rename = "fs.file.unsubscribe.response")]
    FsFileUnsubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUnsubscribeResponsePayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileWriteResponseType {
    #[default]
    #[serde(rename = "fs.file.write.response")]
    FsFileWriteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileWriteResponsePayload {
    pub result: FileWriteResult,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileWriteResultWritten {
    pub status: FileWriteResultWrittenStatus,
    #[serde(rename = "modifiedAt")]
    pub modified_at: String,
    pub size: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileWriteResultConflict {
    pub status: FileWriteResultConflictStatus,
    pub version: FileVersion,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileWriteResultError {
    pub status: FileWriteResultErrorStatus,
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryCreateResponseType {
    #[default]
    #[serde(rename = "fs.entry.create.response")]
    FsEntryCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryCreateResponsePayload {
    pub cwd: String,
    #[serde(rename = "parentPath")]
    pub parent_path: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub path: Option<String>,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryRenameResponseType {
    #[default]
    #[serde(rename = "fs.entry.rename.response")]
    FsEntryRenameResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryRenameResponsePayload {
    pub cwd: String,
    pub path: String,
    #[serde(rename = "renamedPath", deserialize_with = "crate::wire::required")]
    pub renamed_path: Option<String>,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryDuplicateResponseType {
    #[default]
    #[serde(rename = "fs.entry.duplicate.response")]
    FsEntryDuplicateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryDuplicateResponsePayload {
    pub cwd: String,
    pub path: String,
    #[serde(rename = "duplicatedPath", deserialize_with = "crate::wire::required")]
    pub duplicated_path: Option<String>,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEntryDeleteResponseType {
    #[default]
    #[serde(rename = "fs.entry.delete.response")]
    FsEntryDeleteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntryDeleteResponsePayload {
    pub cwd: String,
    pub path: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileUpdateType {
    #[default]
    #[serde(rename = "fs.file.update")]
    FsFileUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUpdatePayload {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub version: FileVersion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconResponseType {
    #[default]
    #[serde(rename = "project_icon_response")]
    ProjectIconResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconResponsePayload {
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub icon: Option<ProjectIconResponsePayloadIcon>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconGetResponseType {
    #[default]
    #[serde(rename = "project.icon.get.response")]
    ProjectIconGetResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconGetResponsePayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub icon: Option<ProjectIconResponsePayloadIcon>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileDownloadTokenResponseType {
    #[default]
    #[serde(rename = "file_download_token_response")]
    FileDownloadTokenResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDownloadTokenResponsePayload {
    pub cwd: String,
    pub path: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub token: Option<String>,
    #[serde(rename = "fileName", deserialize_with = "crate::wire::required")]
    pub file_name: Option<String>,
    #[serde(rename = "mimeType", deserialize_with = "crate::wire::required")]
    pub mime_type: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub size: Option<Number>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileUploadResponseType {
    #[default]
    #[serde(rename = "file.upload.response")]
    FileUploadResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileUploadResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub file: Option<UploadedFileAttachment>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListProviderModelsResponseMessageType {
    #[default]
    #[serde(rename = "list_provider_models_response")]
    ListProviderModelsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderModelsResponseMessagePayload {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ProviderSnapshotEntryModelsItem>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListProviderModesResponseMessageType {
    #[default]
    #[serde(rename = "list_provider_modes_response")]
    ListProviderModesResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderModesResponseMessagePayload {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<AgentMode>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListProviderFeaturesResponseMessageType {
    #[default]
    #[serde(rename = "list_provider_features_response")]
    ListProviderFeaturesResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProviderFeaturesResponseMessagePayload {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<AgentFeature>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderControlsListResponseMessageType {
    #[default]
    #[serde(rename = "provider.controls.list.response")]
    ProviderControlsListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderControlsListResponseMessagePayload {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<Vec<AgentOptionControl>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<IndexMap<String, Value>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListAvailableProvidersResponseType {
    #[default]
    #[serde(rename = "list_available_providers_response")]
    ListAvailableProvidersResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListAvailableProvidersResponsePayload {
    pub providers: Vec<ListAvailableProvidersResponsePayloadProvidersItem>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GetProvidersSnapshotResponseMessageType {
    #[default]
    #[serde(rename = "get_providers_snapshot_response")]
    GetProvidersSnapshotResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetProvidersSnapshotResponseMessagePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub entries: Vec<ProviderSnapshotEntry>,
    #[serde(
        rename = "compactSnapshot",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub compact_snapshot: Option<CompactProviderSnapshot>,
    #[serde(
        rename = "snapshotHash",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub snapshot_hash: Option<String>,
    #[serde(rename = "fetchedAt", default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<IndexMap<String, String>>,
    #[serde(
        rename = "notModified",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub not_modified: Option<bool>,
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderSnapshotEntryStatus {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "loading")]
    Loading,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderSnapshotEntrySource {
    #[serde(rename = "builtin")]
    Builtin,
    #[serde(rename = "custom")]
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSnapshotEntryModelsItem {
    pub provider: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(
        rename = "isSelectable",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_selectable: Option<bool>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "isDefault", default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "contextWindowMaxTokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub context_window_max_tokens: Option<Number>,
    #[serde(
        rename = "thinkingOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_options: Option<Vec<AgentFeatureSelectOptionsItem>>,
    #[serde(
        rename = "defaultThinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_thinking_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProvidersSnapshotUpdateMessageType {
    #[default]
    #[serde(rename = "providers_snapshot_update")]
    ProvidersSnapshotUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProvidersSnapshotUpdateMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub entries: Vec<ProviderSnapshotEntry>,
    #[serde(
        rename = "compactSnapshot",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub compact_snapshot: Option<CompactProviderSnapshot>,
    #[serde(
        rename = "snapshotHash",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub snapshot_hash: Option<String>,
    #[serde(rename = "fetchedAt", default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<IndexMap<String, String>>,
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RefreshProvidersSnapshotResponseMessageType {
    #[default]
    #[serde(rename = "refresh_providers_snapshot_response")]
    RefreshProvidersSnapshotResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefreshProvidersSnapshotResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub acknowledged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderDiagnosticResponseMessageType {
    #[default]
    #[serde(rename = "provider_diagnostic_response")]
    ProviderDiagnosticResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderDiagnosticResponseMessagePayload {
    pub provider: String,
    pub diagnostic: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationInspectResponseMessageType {
    #[default]
    #[serde(rename = "provider.installation.inspect.response")]
    ProviderInstallationInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationInspectResponseMessagePayload {
    pub provider: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub installation: Option<ProviderInstallation>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationInspectionInstalled {
    pub status: ProviderInstallationInspectionInstalledStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationInspectionNotInstalled {
    pub status: ProviderInstallationInspectionNotInstalledStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationInspectionError {
    pub status: ProviderInstallationInspectionErrorStatus,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationCheckUpdatesResponseMessageType {
    #[default]
    #[serde(rename = "provider.installation.check_updates.response")]
    ProviderInstallationCheckUpdatesResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationCheckUpdatesResponseMessagePayload {
    pub provider: String,
    #[serde(rename = "updateCheck", deserialize_with = "crate::wire::required")]
    pub update_check: Option<ProviderInstallationUpdateCheck>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateCheckCurrent {
    pub status: ProviderInstallationUpdateCheckCurrentStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateCheckAvailable {
    pub status: ProviderInstallationUpdateCheckAvailableStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateCheckUnknown {
    pub status: ProviderInstallationUpdateCheckUnknownStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateCheckError {
    pub status: ProviderInstallationUpdateCheckErrorStatus,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateResponseMessageType {
    #[default]
    #[serde(rename = "provider.installation.update.response")]
    ProviderInstallationUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateResponseMessagePayload {
    pub provider: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub update: Option<ProviderInstallationUpdate>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateOperationRunning {
    pub status: ProviderInstallationUpdateOperationRunningStatus,
    pub id: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateOperationSucceeded {
    pub status: ProviderInstallationUpdateOperationSucceededStatus,
    pub id: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "finishedAt")]
    pub finished_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateOperationFailed {
    pub status: ProviderInstallationUpdateOperationFailedStatus,
    pub id: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "finishedAt")]
    pub finished_at: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderInstallationUpdateOutputType {
    #[serde(rename = "stdout")]
    Stdout,
    #[serde(rename = "stderr")]
    Stderr,
    #[serde(rename = "message")]
    Message,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateSubscribeResponseMessageType {
    #[default]
    #[serde(rename = "provider.installation.update.subscribe.response")]
    ProviderInstallationUpdateSubscribeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateSubscribeResponseMessagePayload {
    pub provider: String,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub update: Option<ProviderInstallationUpdate>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateProgressMessageType {
    #[default]
    #[serde(rename = "provider.installation.update.progress")]
    ProviderInstallationUpdateProgress,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateProgressMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub provider: String,
    pub operation: ProviderInstallationUpdateOperation,
    pub output: Vec<ProviderInstallationUpdateOutput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateClearedMessageType {
    #[default]
    #[serde(rename = "provider.installation.update.cleared")]
    ProviderInstallationUpdateCleared,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInstallationUpdateClearedMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub provider: String,
    #[serde(rename = "operationId")]
    pub operation_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderUsageListResponseMessageType {
    #[default]
    #[serde(rename = "provider.usage.list.response")]
    ProviderUsageListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsageListResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    pub providers: Vec<ProviderUsage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderUsageBalanceUnit {
    #[serde(rename = "usd")]
    Usd,
    #[serde(rename = "credits")]
    Credits,
    #[serde(rename = "requests")]
    Requests,
    #[serde(rename = "tokens")]
    Tokens,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageListReportsUpdateMessageType {
    #[default]
    #[serde(rename = "usage.list_reports.update")]
    UsageListReportsUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageListReportsUpdateMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub report: UsageReportEntry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryAccount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

crate::wire::tagged_union! {
    pub enum UsageReportEntryReport by "status" {
        Available(Box<UsageReportEntryReportAvailable>) = "available",
        Unavailable(Box<UsageReportEntryReportUnavailable>) = "unavailable",
        Error(Box<UsageReportEntryReportError>) = "error",
        NotFetched(Box<UsageReportEntryReportNotFetched>) = "not_fetched",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryRefreshDeferred {
    pub reason: String,
    #[serde(rename = "retryAt")]
    pub retry_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryLastSuccessful {
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
    pub report: UsageReportEntryReportAvailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryLoginErrorsItem {
    pub harness: String,
    pub report: UsageReportEntryLoginErrorsItemReport,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageProblemExpired {
    pub kind: UsageProblemExpiredKind,
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
    #[serde(
        rename = "refreshedBy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub refreshed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageProblemRejected {
    pub kind: UsageProblemRejectedKind,
    pub status: i64,
    #[serde(
        rename = "refreshedBy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub refreshed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageProblemNoQuota {
    pub kind: UsageProblemNoQuotaKind,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageListReportsResponseMessageType {
    #[default]
    #[serde(rename = "usage.list_reports.response")]
    UsageListReportsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageListReportsResponseMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListCommandsResponseType {
    #[default]
    #[serde(rename = "list_commands_response")]
    ListCommandsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListCommandsResponsePayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub commands: Vec<ListCommandsResponsePayloadCommandsItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ListTerminalsResponseType {
    #[default]
    #[serde(rename = "list_terminals_response")]
    ListTerminalsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListTerminalsResponsePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub terminals: Vec<ListTerminalsResponsePayloadTerminalsItem>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerminalActivityState {
    #[serde(rename = "idle")]
    Idle,
    #[serde(rename = "working")]
    Working,
    #[serde(rename = "attention")]
    Attention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerminalActivityAttentionReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "needs_input")]
    NeedsInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalsChangedType {
    #[default]
    #[serde(rename = "terminals_changed")]
    TerminalsChanged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalsChangedPayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub terminals: Vec<TerminalsChangedPayloadTerminalsItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreateTerminalResponseType {
    #[default]
    #[serde(rename = "create_terminal_response")]
    CreateTerminalResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTerminalResponsePayload {
    #[serde(deserialize_with = "crate::wire::required")]
    pub terminal: Option<CreateTerminalResponsePayloadTerminal>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RenameTerminalResponseType {
    #[default]
    #[serde(rename = "terminal.rename.response")]
    TerminalRenameResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenameTerminalResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SubscribeTerminalResponseType {
    #[default]
    #[serde(rename = "subscribe_terminal_response")]
    SubscribeTerminalResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SubscribeTerminalResponsePayload {
    Option(Box<SubscribeTerminalResponsePayloadOption>),
    Option_(Box<SubscribeTerminalResponsePayloadOption2>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum KillTerminalResponseType {
    #[default]
    #[serde(rename = "kill_terminal_response")]
    KillTerminalResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KillTerminalResponsePayload {
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub success: bool,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CaptureTerminalResponseType {
    #[default]
    #[serde(rename = "capture_terminal_response")]
    CaptureTerminalResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureTerminalResponsePayload {
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub lines: Vec<String>,
    #[serde(rename = "totalLines")]
    pub total_lines: i64,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalStreamExitType {
    #[default]
    #[serde(rename = "terminal_stream_exit")]
    TerminalStreamExit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalStreamExitPayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalAttentionRequiredType {
    #[default]
    #[serde(rename = "terminal_attention_required")]
    TerminalAttentionRequired,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalAttentionRequiredPayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "serverId", default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub cwd: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    pub reason: TerminalAttentionRequiredPayloadReason,
    pub title: String,
    pub body: String,
    #[serde(rename = "shouldNotify")]
    pub should_notify: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginNotificationMessageType {
    #[default]
    #[serde(rename = "plugin.notification")]
    PluginNotification,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNotificationMessagePayload {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "serverId", default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(rename = "pluginId")]
    pub plugin_id: String,
    #[serde(rename = "notificationId")]
    pub notification_id: String,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<PluginNotificationOpenTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<IndexMap<String, Value>>,
    #[serde(rename = "shouldNotify")]
    pub should_notify: bool,
}

crate::wire::tagged_union! {
    pub enum PluginNotificationOpenTargetOption by "type" {
        Agent(Box<PluginNotificationOpenTargetOptionAgent>) = "agent",
        Workspace(Box<PluginNotificationOpenTargetOptionWorkspace>) = "workspace",
        Screen(Box<PluginNotificationOpenTargetOptionScreen>) = "screen",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNotificationOpenTargetOption2 {
    pub r#type: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatCreateResponseType {
    #[default]
    #[serde(rename = "chat/create/response")]
    ChatCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatCreateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub room: Option<ChatRoomDetail>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatListResponseType {
    #[default]
    #[serde(rename = "chat/list/response")]
    ChatListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub rooms: Vec<ChatRoomDetail>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatInspectResponseType {
    #[default]
    #[serde(rename = "chat/inspect/response")]
    ChatInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub room: Option<ChatRoomDetail>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatDeleteResponseType {
    #[default]
    #[serde(rename = "chat/delete/response")]
    ChatDeleteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatDeleteResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub room: Option<ChatRoomDetail>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatPostResponseType {
    #[default]
    #[serde(rename = "chat/post/response")]
    ChatPostResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatPostResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub message: Option<ChatMessage>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatReadResponseType {
    #[default]
    #[serde(rename = "chat/read/response")]
    ChatReadResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatReadResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub messages: Vec<ChatMessage>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChatWaitResponseType {
    #[default]
    #[serde(rename = "chat/wait/response")]
    ChatWaitResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatWaitResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub messages: Vec<ChatMessage>,
    #[serde(rename = "timedOut")]
    pub timed_out: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCreateResponseType {
    #[default]
    #[serde(rename = "schedule/create/response")]
    ScheduleCreateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCreateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub schedule: Option<ScheduleSummary>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleTargetAgent {
    pub r#type: ScheduleTargetAgentType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleTargetNewAgent {
    pub r#type: ScheduleTargetNewAgentType,
    pub config: ScheduleTargetNewAgentConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleListResponseType {
    #[default]
    #[serde(rename = "schedule/list/response")]
    ScheduleListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub schedules: Vec<ScheduleSummary>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechLocalModelsListResponseType {
    #[default]
    #[serde(rename = "speech.local_models.list.response")]
    SpeechLocalModelsListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub models: Vec<LocalSpeechModel>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechLocalModelsDownloadResponseType {
    #[default]
    #[serde(rename = "speech.local_models.download.response")]
    SpeechLocalModelsDownloadResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsDownloadResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechLocalModelsDeleteResponseType {
    #[default]
    #[serde(rename = "speech.local_models.delete.response")]
    SpeechLocalModelsDeleteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechLocalModelsDeleteResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleInspectResponseType {
    #[default]
    #[serde(rename = "schedule/inspect/response")]
    ScheduleInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub schedule: Option<StoredSchedule>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScheduleRunStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "succeeded")]
    Succeeded,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleLogsResponseType {
    #[default]
    #[serde(rename = "schedule/logs/response")]
    ScheduleLogsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleLogsResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub runs: Vec<ScheduleRun>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SchedulePauseResponseType {
    #[default]
    #[serde(rename = "schedule/pause/response")]
    SchedulePauseResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchedulePauseResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub schedule: Option<ScheduleSummary>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleResumeResponseType {
    #[default]
    #[serde(rename = "schedule/resume/response")]
    ScheduleResumeResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleResumeResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub schedule: Option<ScheduleSummary>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleDeleteResponseType {
    #[default]
    #[serde(rename = "schedule/delete/response")]
    ScheduleDeleteResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleDeleteResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleRunOnceResponseType {
    #[default]
    #[serde(rename = "schedule/run-once/response")]
    ScheduleRunOnceResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRunOnceResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub schedule: Option<StoredSchedule>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleUpdateResponseType {
    #[default]
    #[serde(rename = "schedule/update/response")]
    ScheduleUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub schedule: Option<StoredSchedule>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopRunResponseType {
    #[default]
    #[serde(rename = "loop/run/response")]
    LoopRunResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopRunResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub r#loop: Option<LoopRecord>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopRecordStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "succeeded")]
    Succeeded,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "stopped")]
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopIterationRecordStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "succeeded")]
    Succeeded,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "stopped")]
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopIterationRecordWorkerOutcome {
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "canceled")]
    Canceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopLogEntrySource {
    #[serde(rename = "loop")]
    Loop,
    #[serde(rename = "worker")]
    Worker,
    #[serde(rename = "verifier")]
    Verifier,
    #[serde(rename = "verify-check")]
    VerifyCheck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopLogEntryLevel {
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopListResponseType {
    #[default]
    #[serde(rename = "loop/list/response")]
    LoopListResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopListResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub loops: Vec<LoopListItem>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopListItemStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "succeeded")]
    Succeeded,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "stopped")]
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopInspectResponseType {
    #[default]
    #[serde(rename = "loop/inspect/response")]
    LoopInspectResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopInspectResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub r#loop: Option<LoopRecord>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopLogsResponseType {
    #[default]
    #[serde(rename = "loop/logs/response")]
    LoopLogsResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopLogsResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub r#loop: Option<LoopRecord>,
    pub entries: Vec<LoopLogEntry>,
    #[serde(rename = "nextCursor")]
    pub next_cursor: i64,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LoopStopResponseType {
    #[default]
    #[serde(rename = "loop/stop/response")]
    LoopStopResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopStopResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub r#loop: Option<LoopRecord>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonUpdateProgressMessageType {
    #[default]
    #[serde(rename = "daemon.update.progress")]
    DaemonUpdateProgress,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonUpdateProgressMessagePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub phase: DaemonUpdateProgressMessagePayloadPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DaemonUpdateResponseType {
    #[default]
    #[serde(rename = "daemon.update.response")]
    DaemonUpdateResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonUpdateResponsePayload {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
    #[serde(rename = "previousVersion", deserialize_with = "crate::wire::required")]
    pub previous_version: Option<String>,
    #[serde(rename = "newVersion", deserialize_with = "crate::wire::required")]
    pub new_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSHelloRejectedMessageType {
    #[default]
    #[serde(rename = "hello.rejected")]
    HelloRejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSTunnelReadyMessageType {
    #[default]
    #[serde(rename = "tunnel_ready")]
    TunnelReady,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSTunnelErrorMessageType {
    #[default]
    #[serde(rename = "tunnel_error")]
    TunnelError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSHelloMessageAuthPassword {
    pub kind: WSHelloMessageAuthPasswordKind,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WSHelloMessageAuthLocalCredential {
    pub kind: WSHelloMessageAuthLocalCredentialKind,
    pub token: String,
}

crate::wire::tagged_union! {
    pub enum HubExecutionAgentCreateRequestToolPolicyPreapprovedItem by "kind" {
        Mcp(Box<HubExecutionAgentCreateRequestToolPolicyPreapprovedItemMcp>) = "mcp",
        Tool(Box<HubExecutionAgentCreateRequestToolPolicyPreapprovedItemTool>) = "tool",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HubExecutionAgentCreateRequestToolPolicyUnmatched {
    #[serde(rename = "ask")]
    Ask,
    #[serde(rename = "deny")]
    Deny,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequestMcpServersValueStdio {
    pub r#type: HubExecutionAgentCreateRequestMcpServersValueStdioType,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
    #[serde(
        rename = "alwaysLoad",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub always_load: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequestMcpServersValueHttp {
    pub r#type: HubExecutionAgentCreateRequestMcpServersValueHttpType,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<IndexMap<String, String>>,
    #[serde(
        rename = "alwaysLoad",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub always_load: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequestMcpServersValueSse {
    pub r#type: HubExecutionAgentCreateRequestMcpServersValueSseType,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<IndexMap<String, String>>,
    #[serde(
        rename = "alwaysLoad",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub always_load: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreateAgentWorktreeTargetBranchOffMode {
    #[default]
    #[serde(rename = "branch-off")]
    BranchOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreateAgentWorktreeTargetCheckoutBranchMode {
    #[default]
    #[serde(rename = "checkout-branch")]
    CheckoutBranch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CreateAgentWorktreeTargetCheckoutPrMode {
    #[default]
    #[serde(rename = "checkout-pr")]
    CheckoutPr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationExecuteResponsePayloadOk {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub ok: True,
    pub result: BrowserAutomationResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogs: Option<Vec<BrowserAutomationDialogEvent>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserAutomationExecuteResponsePayloadError {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub ok: False,
    pub error: BrowserAutomationError,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogs: Option<Vec<BrowserAutomationDialogEvent>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentsRequestMessageSortItemKey {
    #[serde(rename = "status_priority")]
    StatusPriority,
    #[serde(rename = "created_at")]
    CreatedAt,
    #[serde(rename = "updated_at")]
    UpdatedAt,
    #[serde(rename = "title")]
    Title,
    #[serde(rename = "archived_at")]
    ArchivedAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentsRequestMessageSortItemDirection {
    #[serde(rename = "asc")]
    Asc,
    #[serde(rename = "desc")]
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentHistoryRequestMessageSortItemKey {
    #[serde(rename = "status_priority")]
    StatusPriority,
    #[serde(rename = "created_at")]
    CreatedAt,
    #[serde(rename = "updated_at")]
    UpdatedAt,
    #[serde(rename = "title")]
    Title,
    #[serde(rename = "archived_at")]
    ArchivedAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentHistoryRequestMessageSortItemDirection {
    #[serde(rename = "asc")]
    Asc,
    #[serde(rename = "desc")]
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchWorkspacesRequestMessageSortItemKey {
    #[serde(rename = "status_priority")]
    StatusPriority,
    #[serde(rename = "activity_at")]
    ActivityAt,
    #[serde(rename = "name")]
    Name,
    #[serde(rename = "project_id")]
    ProjectId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchWorkspacesRequestMessageSortItemDirection {
    #[serde(rename = "asc")]
    Asc,
    #[serde(rename = "desc")]
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconSourceAutomaticType {
    #[default]
    #[serde(rename = "automatic")]
    Automatic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectIconSourceUploadType {
    #[default]
    #[serde(rename = "upload")]
    Upload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentAttachmentTextType {
    #[default]
    #[serde(rename = "text")]
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentAttachmentTextMimeType {
    #[default]
    #[serde(rename = "text/plain")]
    TextPlain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdateSelectionGitKind {
    #[default]
    #[serde(rename = "git")]
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdateSelectionNpmKind {
    #[default]
    #[serde(rename = "npm")]
    Npm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceIdentityDirectoryKind {
    #[default]
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceIdentityGitKind {
    #[default]
    #[serde(rename = "git")]
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginSourceIdentityNpmKind {
    #[default]
    #[serde(rename = "npm")]
    Npm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdateTargetGitKind {
    #[default]
    #[serde(rename = "git")]
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginUpdateTargetNpmKind {
    #[default]
    #[serde(rename = "npm")]
    Npm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineAppendRequestItemType {
    #[default]
    #[serde(rename = "plugin")]
    Plugin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillSelectionAllMode {
    #[default]
    #[serde(rename = "all")]
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillSelectionCustomMode {
    #[default]
    #[serde(rename = "custom")]
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchProvidersValueAdditionalModelsItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "isDefault", default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutableDaemonConfigPatchMetadataGenerationProvidersItem {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpeechSettingsPatchDictationStt {
    Local(Box<SpeechSettingsPatchDictationSttLocal>),
    Openai(Box<SpeechSettingsPatchDictationSttOpenai>),
    Option(Box<SpeechSettingsPatchDictationSttOption>),
    Option_(Box<SpeechSettingsPatchDictationSttOption2>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpeechSettingsPatchVoiceModeTts {
    Local(Box<SpeechSettingsPatchVoiceModeTtsLocal>),
    Openai(Box<SpeechSettingsPatchVoiceModeTtsOpenai>),
    Option(Box<SpeechSettingsPatchVoiceModeTtsOption>),
    Option_(Box<SpeechSettingsPatchVoiceModeTtsOption2>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceModeLlm {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub provider: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceModeTurnDetection {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub provider: Option<Option<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoConfigRawMetadataGenerationTitle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreateAgentRequestMessageGitAction {
    #[serde(rename = "branch-off")]
    BranchOff,
    #[serde(rename = "checkout")]
    Checkout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionResponseAllowBehavior {
    #[default]
    #[serde(rename = "allow")]
    Allow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionResponseDenyBehavior {
    #[default]
    #[serde(rename = "deny")]
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffEndpointRevKind {
    #[default]
    #[serde(rename = "rev")]
    Rev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffEndpointIndexKind {
    #[default]
    #[serde(rename = "index")]
    Index,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffEndpointWorktreeKind {
    #[default]
    #[serde(rename = "worktree")]
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiffEndpointEmptyKind {
    #[default]
    #[serde(rename = "empty")]
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutDiffGetRequestCompareMode {
    #[serde(rename = "uncommitted")]
    Uncommitted,
    #[serde(rename = "base")]
    Base,
    #[serde(rename = "all")]
    All,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreateRequestSourceDirectory {
    pub kind: WorkspaceCreateRequestSourceDirectoryKind,
    pub path: String,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreateRequestSourceManagedDirectory {
    pub kind: WorkspaceCreateRequestSourceManagedDirectoryKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceCreateRequestSourceWorktree {
    pub kind: WorkspaceCreateRequestSourceWorktreeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<WorkspaceCreateRequestSourceWorktreeAction>,
    #[serde(rename = "refName", default, skip_serializing_if = "Option::is_none")]
    pub ref_name: Option<String>,
    #[serde(
        rename = "baseBranch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub base_branch: Option<String>,
    #[serde(
        rename = "branchName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub branch_name: Option<String>,
    #[serde(
        rename = "checkoutSource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub checkout_source: Option<ChangeRequestCheckoutSource>,
    #[serde(
        rename = "githubPrNumber",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub github_pr_number: Option<i64>,
    #[serde(
        rename = "worktreeSlug",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub worktree_slug: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubscribeTerminalRequestRestoreMode {
    #[serde(rename = "live")]
    Live,
    #[serde(rename = "visible-snapshot")]
    VisibleSnapshot,
    #[serde(rename = "full-snapshot")]
    FullSnapshot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalRequestRestoreSize {
    pub rows: i64,
    pub cols: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalInputMessageInput {
    pub r#type: TerminalInputMessageInputType,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalInputMessageResize {
    pub r#type: TerminalInputMessageResizeType,
    pub rows: Number,
    pub cols: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TerminalInputMessageResizeIntent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalInputMessageMouse {
    pub r#type: TerminalInputMessageMouseType,
    pub row: Number,
    pub col: Number,
    pub button: Number,
    pub action: TerminalInputMessageMouseAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalInputMessagePalette {
    pub r#type: TerminalInputMessagePaletteType,
    #[serde(rename = "defaultColors")]
    pub default_colors: TerminalDefaultColors,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TerminalInputMessagePaletteIntent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCreateRequestTargetSelf {
    pub r#type: ScheduleCreateRequestTargetSelfType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCreateRequestTargetAgent {
    pub r#type: ScheduleCreateRequestTargetAgentType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCreateRequestTargetNewAgent {
    pub r#type: ScheduleCreateRequestTargetNewAgentType,
    pub config: ScheduleTargetNewAgentConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCadenceEveryType {
    #[default]
    #[serde(rename = "every")]
    Every,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCadenceCronType {
    #[default]
    #[serde(rename = "cron")]
    Cron,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScheduleUpdateRequestNewAgentConfigIsolation {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "worktree")]
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelProviderAvailabilityAvailableStatus {
    #[default]
    #[serde(rename = "available")]
    Available,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TunnelProviderAvailabilityUnavailableStatus {
    #[default]
    #[serde(rename = "unavailable")]
    Unavailable,
}

crate::wire::tagged_union! {
    pub enum HubExecutionAgentCreateResponsePayloadError by "code" {
        ProviderOptionsInvalid(Box<HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalid>) = "provider_options_invalid",
        ToolPolicyUnsupported(Box<HubExecutionAgentCreateResponsePayloadErrorToolPolicyUnsupported>) = "tool_policy_unsupported",
        CreateFailed(Box<HubExecutionAgentCreateResponsePayloadErrorCreateFailed>) = "create_failed",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailShell {
    pub r#type: AgentPermissionRequestPayloadDetailShellType,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(
        rename = "exitCode",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub exit_code: Option<Option<Number>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailRead {
    pub r#type: AgentPermissionRequestPayloadDetailReadType,
    #[serde(rename = "filePath")]
    pub file_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailEdit {
    pub r#type: AgentPermissionRequestPayloadDetailEditType,
    #[serde(rename = "filePath")]
    pub file_path: String,
    #[serde(rename = "oldString", default, skip_serializing_if = "Option::is_none")]
    pub old_string: Option<String>,
    #[serde(rename = "newString", default, skip_serializing_if = "Option::is_none")]
    pub new_string: Option<String>,
    #[serde(
        rename = "unifiedDiff",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub unified_diff: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailWrite {
    pub r#type: AgentPermissionRequestPayloadDetailWriteType,
    #[serde(rename = "filePath")]
    pub file_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailSearch {
    pub r#type: AgentPermissionRequestPayloadDetailSearchType,
    pub query: String,
    #[serde(rename = "toolName", default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<AgentPermissionRequestPayloadDetailSearchToolName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(rename = "filePaths", default, skip_serializing_if = "Option::is_none")]
    pub file_paths: Option<Vec<String>>,
    #[serde(
        rename = "webResults",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub web_results: Option<Vec<AgentPermissionRequestPayloadDetailSearchWebResultsItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Vec<String>>,
    #[serde(rename = "numFiles", default, skip_serializing_if = "Option::is_none")]
    pub num_files: Option<Number>,
    #[serde(
        rename = "numMatches",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub num_matches: Option<Number>,
    #[serde(
        rename = "durationMs",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<Number>,
    #[serde(
        rename = "durationSeconds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_seconds: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<AgentPermissionRequestPayloadDetailSearchMode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailFetch {
    pub r#type: AgentPermissionRequestPayloadDetailFetchType,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Number>,
    #[serde(rename = "codeText", default, skip_serializing_if = "Option::is_none")]
    pub code_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Number>,
    #[serde(
        rename = "durationMs",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailSubAgent {
    pub r#type: AgentPermissionRequestPayloadDetailSubAgentType,
    #[serde(
        rename = "subAgentType",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub sub_agent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(
        rename = "childSessionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub child_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<AgentPermissionRequestPayloadDetailSubAgentActionsItem>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailPlainText {
    pub r#type: AgentPermissionRequestPayloadDetailPlainTextType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<AgentPermissionRequestPayloadDetailPlainTextIcon>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailPlan {
    pub r#type: AgentPermissionRequestPayloadDetailPlanType,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailUnknown {
    pub r#type: AgentPermissionRequestPayloadDetailUnknownType,
    pub input: AgentPermissionRequestPayloadDetailUnknownInput,
    pub output: AgentPermissionRequestPayloadDetailUnknownInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadActionsItemBehavior {
    #[serde(rename = "allow")]
    Allow,
    #[serde(rename = "deny")]
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadActionsItemVariant {
    #[serde(rename = "primary")]
    Primary,
    #[serde(rename = "secondary")]
    Secondary,
    #[serde(rename = "danger")]
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadActionsItemIntent {
    #[serde(rename = "implement")]
    Implement,
    #[serde(rename = "implement_resume")]
    ImplementResume,
    #[serde(rename = "dismiss")]
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadThreadStartedType {
    #[default]
    #[serde(rename = "thread_started")]
    ThreadStarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadTurnStartedType {
    #[default]
    #[serde(rename = "turn_started")]
    TurnStarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadTurnCompletedType {
    #[default]
    #[serde(rename = "turn_completed")]
    TurnCompleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadTurnFailedType {
    #[default]
    #[serde(rename = "turn_failed")]
    TurnFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadTurnCanceledType {
    #[default]
    #[serde(rename = "turn_canceled")]
    TurnCanceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadTimelineType {
    #[default]
    #[serde(rename = "timeline")]
    Timeline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadPermissionRequestedType {
    #[default]
    #[serde(rename = "permission_requested")]
    PermissionRequested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadPermissionResolvedType {
    #[default]
    #[serde(rename = "permission_resolved")]
    PermissionResolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentStreamEventPayloadAttentionRequiredType {
    #[default]
    #[serde(rename = "attention_required")]
    AttentionRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentStreamEventPayloadAttentionRequiredReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "permission")]
    Permission,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadAttentionRequiredNotification {
    pub title: String,
    pub body: String,
    pub data: AgentStreamEventPayloadAttentionRequiredNotificationData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadUserMessageType {
    #[default]
    #[serde(rename = "user_message")]
    UserMessage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadAssistantMessageType {
    #[default]
    #[serde(rename = "assistant_message")]
    AssistantMessage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadReasoningType {
    #[default]
    #[serde(rename = "reasoning")]
    Reasoning,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadOptionRunning {
    #[serde(
        rename = "agentMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_message: Option<AgentMessage>,
    pub r#type: AgentTimelineItemPayloadOptionRunningType,
    #[serde(rename = "callId")]
    pub call_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<AgentPermissionRequestPayloadMcp>,
    pub detail: AgentPermissionRequestPayloadDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    pub status: AgentTimelineItemPayloadOptionRunningStatus,
    pub error: (),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadOptionCompleted {
    #[serde(
        rename = "agentMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_message: Option<AgentMessage>,
    pub r#type: AgentTimelineItemPayloadOptionRunningType,
    #[serde(rename = "callId")]
    pub call_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<AgentPermissionRequestPayloadMcp>,
    pub detail: AgentPermissionRequestPayloadDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    pub status: AgentTimelineItemPayloadOptionCompletedStatus,
    pub error: (),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadOptionFailed {
    #[serde(
        rename = "agentMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_message: Option<AgentMessage>,
    pub r#type: AgentTimelineItemPayloadOptionRunningType,
    #[serde(rename = "callId")]
    pub call_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<AgentPermissionRequestPayloadMcp>,
    pub detail: AgentPermissionRequestPayloadDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    pub status: AgentTimelineItemPayloadOptionFailedStatus,
    pub error: AgentTimelineItemPayloadOptionFailedError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadOptionCanceled {
    #[serde(
        rename = "agentMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_message: Option<AgentMessage>,
    pub r#type: AgentTimelineItemPayloadOptionRunningType,
    #[serde(rename = "callId")]
    pub call_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<AgentPermissionRequestPayloadMcp>,
    pub detail: AgentPermissionRequestPayloadDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<IndexMap<String, Value>>,
    pub status: AgentTimelineItemPayloadOptionCanceledStatus,
    pub error: (),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadTodoType {
    #[default]
    #[serde(rename = "todo")]
    Todo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadTodoItemsItem {
    pub text: String,
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AgentTimelineItemPayloadTodoItemsItemStatus>,
    #[serde(
        rename = "activeForm",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub active_form: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadErrorType {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadNotificationType {
    #[default]
    #[serde(rename = "notification")]
    Notification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTimelineItemPayloadNotificationLevel {
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadCompactionType {
    #[default]
    #[serde(rename = "compaction")]
    Compaction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTimelineItemPayloadCompactionStatus {
    #[serde(rename = "loading")]
    Loading,
    #[serde(rename = "completed")]
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTimelineItemPayloadCompactionTrigger {
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "manual")]
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadPluginType {
    #[default]
    #[serde(rename = "plugin")]
    Plugin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadProviderSwitchType {
    #[default]
    #[serde(rename = "provider_switch")]
    ProviderSwitch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadProviderSwitchContext {
    #[serde(rename = "includedItems")]
    pub included_items: i64,
    pub truncated: bool,
    #[serde(rename = "charCount")]
    pub char_count: i64,
    #[serde(rename = "budgetChars")]
    pub budget_chars: i64,
    #[serde(
        rename = "omittedReasons",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub omitted_reasons: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserAutomationClickCommandArgsButton {
    #[serde(rename = "left")]
    Left,
    #[serde(rename = "right")]
    Right,
    #[serde(rename = "middle")]
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserAutomationClickCommandArgsModifiersItem {
    #[serde(rename = "Alt")]
    Alt,
    #[serde(rename = "Control")]
    Control,
    #[serde(rename = "Meta")]
    Meta,
    #[serde(rename = "Shift")]
    Shift,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginCatalogGetResponsePayloadPluginsItem {
    pub id: String,
    #[serde(
        rename = "clientBundle",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_bundle: Option<String>,
    #[serde(
        rename = "clientBundleHash",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub client_bundle_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirements: Option<PluginRequirements>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentSkillsGetStatusResponsePayloadState {
    #[serde(rename = "not-installed")]
    NotInstalled,
    #[serde(rename = "up-to-date")]
    UpToDate,
    #[serde(rename = "drift")]
    Drift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillOperationAddKind {
    #[default]
    #[serde(rename = "add")]
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillOperationUpdateKind {
    #[default]
    #[serde(rename = "update")]
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentSkillOperationDeleteKind {
    #[default]
    #[serde(rename = "delete")]
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtifactMessagePayloadType {
    #[serde(rename = "markdown")]
    Markdown,
    #[serde(rename = "diff")]
    Diff,
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "code")]
    Code,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUpdateMessagePayloadUpsert {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: AgentUpdateMessagePayloadUpsertKind,
    pub agent: AgentSnapshotPayload,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub project: Option<Option<ProjectPlacementPayload>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUpdateMessagePayloadRemove {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: AgentUpdateMessagePayloadRemoveKind,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceUpdateMessagePayloadUpsert {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: WorkspaceUpdateMessagePayloadUpsertKind,
    pub workspace: CreationSnapshotWorkspace,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceUpdateMessagePayloadRemove {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: WorkspaceUpdateMessagePayloadRemoveKind,
    pub id: String,
    #[serde(
        rename = "emptyProject",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub empty_project: Option<WorkspaceProjectDescriptorPayload>,
    #[serde(
        rename = "removedProjectId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListResponsePayloadSync {
    pub mode: WorkspaceLabelListResponsePayloadSyncMode,
    pub generation: String,
    #[serde(rename = "headSeq")]
    pub head_seq: i64,
    pub removals: Vec<WorkspaceLabelListResponsePayloadSyncRemovalsItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelUpdatePayloadUpsert {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: WorkspaceLabelUpdatePayloadUpsertKind,
    pub label: WorkspaceLabelDefinition,
    #[serde(
        rename = "previousName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub previous_name: Option<String>,
    pub generation: String,
    pub seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelUpdatePayloadRemove {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: WorkspaceLabelUpdatePayloadRemoveKind,
    pub name: String,
    pub generation: String,
    pub seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectUpdateMessagePayloadUpsert {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: ProjectUpdateMessagePayloadUpsertKind,
    pub project: WorkspaceProjectDescriptorPayload,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectUpdateMessagePayloadRemove {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: ProjectUpdateMessagePayloadRemoveKind,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectListResponseMessagePayloadSync {
    pub generation: String,
    #[serde(rename = "headSeq")]
    pub head_seq: i64,
    pub mode: ProjectListResponseMessagePayloadSyncMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ProjectListResponseMessagePayloadSyncReason>,
    pub removals: Vec<ProjectListResponseMessagePayloadSyncRemovalsItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSuggestionsResponsePayloadProviderErrorsItem {
    pub provider: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceSetupProgressMessagePayloadStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "blocked")]
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupProgressMessagePayloadBlockedSource {
    pub kind: WorkspaceSetupProgressMessagePayloadBlockedSourceKind,
    pub forge: String,
    pub number: i64,
    #[serde(rename = "headRepository")]
    pub head_repository: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupSnapshotDetailType {
    #[default]
    #[serde(rename = "worktree_setup")]
    WorktreeSetup,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetupSnapshotDetailCommandsItem {
    pub index: i64,
    pub command: String,
    pub cwd: String,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    pub status: WorkspaceSetupSnapshotDetailCommandsItemStatus,
    #[serde(rename = "exitCode", deserialize_with = "crate::wire::required")]
    pub exit_code: Option<Number>,
    #[serde(
        rename = "durationMs",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<Number>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupSnapshotBlockedSourceKind {
    #[default]
    #[serde(rename = "change_request")]
    ChangeRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsResponseMessagePayloadEntriesItem {
    pub agent: AgentSnapshotPayload,
    #[serde(deserialize_with = "crate::wire::required")]
    pub project: Option<ProjectPlacementPayload>,
    #[serde(
        rename = "searchScore",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub search_score: Option<Number>,
    #[serde(
        rename = "searchMatches",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub search_matches: Option<Vec<AgentSearchMatch>>,
    #[serde(rename = "syncSeq", default, skip_serializing_if = "Option::is_none")]
    pub sync_seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentsResponseMessagePayloadPageInfo {
    #[serde(rename = "nextCursor", deserialize_with = "crate::wire::required")]
    pub next_cursor: Option<String>,
    #[serde(rename = "prevCursor", deserialize_with = "crate::wire::required")]
    pub prev_cursor: Option<String>,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
    #[serde(
        rename = "totalCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub total_count: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchRecentProviderSessionsResponseMessagePayloadProviderErrorsItem {
    pub provider: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchWorkspacesResponseMessagePayloadPageInfo {
    #[serde(rename = "nextCursor", deserialize_with = "crate::wire::required")]
    pub next_cursor: Option<String>,
    #[serde(rename = "prevCursor", deserialize_with = "crate::wire::required")]
    pub prev_cursor: Option<String>,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
    #[serde(
        rename = "totalCount",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub total_count: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectAddResponsePayloadErrorCode {
    #[default]
    #[serde(rename = "directory_not_found")]
    DirectoryNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OpenProjectResponseMessagePayloadErrorCode {
    #[default]
    #[serde(rename = "directory_not_found")]
    DirectoryNotFound,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceGithubSearchRepositoriesResponsePayloadSuccess {
    pub status: WorkspaceGithubSearchRepositoriesResponsePayloadSuccessStatus,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub repositories: Vec<GithubRepository>,
    pub available: True,
    pub error: (),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceGithubSearchRepositoriesResponsePayloadUnavailable {
    pub status: WorkspaceGithubSearchRepositoriesResponsePayloadUnavailableStatus,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub repositories: Vec<GithubRepository>,
    pub reason: WorkspaceGithubSearchRepositoriesResponsePayloadUnavailableReason,
    pub available: False,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceGithubSearchRepositoriesResponsePayloadUnauthenticated {
    pub status: WorkspaceGithubSearchRepositoriesResponsePayloadUnauthenticatedStatus,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub repositories: Vec<GithubRepository>,
    pub available: False,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceGithubSearchRepositoriesResponsePayloadError {
    pub status: WorkspaceGithubSearchRepositoriesResponsePayloadErrorStatus,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub repositories: Vec<GithubRepository>,
    pub available: True,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyListAvailableEditorsResponseMessagePayloadEditorsItem {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveWorkspaceResponseMessagePayloadDirectoryLeftBehind {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentTimelineResponseMessagePayloadDirection {
    #[serde(rename = "tail")]
    Tail,
    #[serde(rename = "before")]
    Before,
    #[serde(rename = "after")]
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FetchAgentTimelineResponseMessagePayloadProjection {
    #[serde(rename = "projected")]
    Projected,
    #[serde(rename = "canonical")]
    Canonical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchAgentTimelineResponseMessagePayloadWindow {
    #[serde(rename = "minSeq")]
    pub min_seq: i64,
    #[serde(rename = "maxSeq")]
    pub max_seq: i64,
    #[serde(rename = "nextSeq")]
    pub next_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineSearchResponseMessagePayloadLocationsItem {
    pub seq: i64,
    pub role: AgentTimelineSearchResponseMessagePayloadLocationsItemRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineListPromptsResponseMessagePayloadPromptsItem {
    pub seq: i64,
    pub timestamp: String,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentsArchiveResponseMessagePayloadArchivedItem {
    #[serde(rename = "subagentId")]
    pub subagent_id: String,
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderSubagentTimelineResponseMessagePayloadDirection {
    #[serde(rename = "tail")]
    Tail,
    #[serde(rename = "before")]
    Before,
    #[serde(rename = "after")]
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentTimelineResponseMessagePayloadProjection {
    #[default]
    #[serde(rename = "projected")]
    Projected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentTimelineResponseMessagePayloadWindow {
    #[serde(rename = "minSeq")]
    pub min_seq: i64,
    #[serde(rename = "maxSeq")]
    pub max_seq: i64,
    #[serde(rename = "nextSeq")]
    pub next_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentTimelineResponseMessagePayloadRowsItem {
    pub item: AgentTimelineItemPayload,
    pub timestamp: String,
    pub seq: i64,
    #[serde(rename = "seqStart", default, skip_serializing_if = "Option::is_none")]
    pub seq_start: Option<i64>,
    #[serde(rename = "seqEnd", default, skip_serializing_if = "Option::is_none")]
    pub seq_end: Option<i64>,
    #[serde(
        rename = "sourceSeqRanges",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_seq_ranges:
        Option<Vec<ProviderSubagentTimelineResponseMessagePayloadRowsItemSourceSeqRangesItem>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentUpdateMessagePayloadUpsert {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: ProviderSubagentUpdateMessagePayloadUpsertKind,
    pub subagent: ProviderSubagentDescriptorPayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentUpdateMessagePayloadTimeline {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: ProviderSubagentUpdateMessagePayloadTimelineKind,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(rename = "subagentId")]
    pub subagent_id: String,
    pub provider: String,
    pub item: AgentTimelineItemPayload,
    pub timestamp: String,
    pub seq: i64,
    pub epoch: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentUpdateMessagePayloadRemove {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub kind: ProviderSubagentUpdateMessagePayloadRemoveKind,
    #[serde(rename = "parentAgentId")]
    pub parent_agent_id: String,
    #[serde(rename = "subagentId")]
    pub subagent_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncResponseMessagePayloadSnapshot {
    pub items: Vec<AgentQueueSyncResponseMessagePayloadSnapshotItemsItem>,
    pub meta: AgentQueueSyncResponseMessagePayloadSnapshotMeta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncResponseMessagePayloadDelta {
    pub upserts: Vec<AgentQueueSyncResponseMessagePayloadSnapshotItemsItem>,
    pub removals: Vec<VersionedRemoval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<AgentQueueSyncResponseMessagePayloadSnapshotMeta>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum QueuedMessageSenderUserKind {
    #[default]
    #[serde(rename = "user")]
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum QueuedMessageSenderAgentMessageKind {
    #[default]
    #[serde(rename = "agent_message")]
    AgentMessage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum QueuedMessageSenderAgentNotificationKind {
    #[default]
    #[serde(rename = "agent_notification")]
    AgentNotification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QueuedMessageSenderAgentNotificationEvent {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "errored")]
    Errored,
    #[serde(rename = "permission-required")]
    PermissionRequired,
    #[serde(rename = "closed")]
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum QueuedMessageSenderChangeRequestUpdateKind {
    #[default]
    #[serde(rename = "change_request_update")]
    ChangeRequestUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshot {
    pub items: Vec<ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshotItemsItem>,
    pub meta: ArchiveHeadMeta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta {
    pub upserts: Vec<ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshotItemsItem>,
    pub removals: Vec<VersionedRemoval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<ArchiveHeadMeta>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncResponseMessagePayloadSnapshot {
    pub items: Vec<ArchivedAgentHeadSyncResponseMessagePayloadSnapshotItemsItem>,
    pub meta: ArchiveHeadMeta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncResponseMessagePayloadDelta {
    pub upserts: Vec<ArchivedAgentHeadSyncResponseMessagePayloadSnapshotItemsItem>,
    pub removals: Vec<VersionedRemoval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<ArchiveHeadMeta>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentAttentionRequiredMessagePayloadReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "permission")]
    Permission,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentAttentionRequiredMessagePayloadNotification {
    pub title: String,
    pub body: String,
    pub data: AgentAttentionRequiredMessagePayloadNotificationData,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClearAgentAttentionResponseMessagePayloadAgentId {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceSetupStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "blocked")]
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceProjectKind {
    #[serde(rename = "git")]
    Git,
    #[serde(rename = "non_git")]
    NonGit,
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceWorkspaceKind {
    #[serde(rename = "directory")]
    Directory,
    #[serde(rename = "local_checkout")]
    LocalCheckout,
    #[serde(rename = "checkout")]
    Checkout,
    #[serde(rename = "worktree")]
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceStatus {
    #[serde(rename = "needs_input")]
    NeedsInput,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "waiting")]
    Waiting,
    #[serde(rename = "attention")]
    Attention,
    #[serde(rename = "done")]
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceDiffStat {
    pub additions: Number,
    pub deletions: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceGitRuntime {
    #[serde(
        rename = "currentBranch",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub current_branch: Option<Option<String>>,
    #[serde(
        rename = "remoteUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub remote_url: Option<Option<String>>,
    #[serde(
        rename = "isPaseoOwnedWorktree",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_paseo_owned_worktree: Option<bool>,
    #[serde(
        rename = "isDirty",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub is_dirty: Option<Option<bool>>,
    #[serde(
        rename = "aheadBehind",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub ahead_behind: Option<Option<CreationSnapshotWorkspaceGitRuntimeAheadBehind>>,
    #[serde(
        rename = "aheadOfOrigin",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub ahead_of_origin: Option<Option<Number>>,
    #[serde(
        rename = "behindOfOrigin",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub behind_of_origin: Option<Option<Number>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceGithubRuntime {
    #[serde(
        rename = "featuresEnabled",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub features_enabled: Option<bool>,
    #[serde(
        rename = "pullRequest",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pull_request: Option<Option<CreationSnapshotWorkspaceGithubRuntimePullRequest>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<CreationSnapshotWorkspaceGithubRuntimeError>>,
    #[serde(
        rename = "refreshedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub refreshed_at: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspaceClearAttentionResponsePayloadWorkspaceId {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceClearAttentionResponsePayloadResultsItem {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(rename = "clearedAgentIds")]
    pub cleared_agent_ids: Vec<String>,
    pub success: bool,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SendAgentMessageResponseMessagePayloadDeliveryStatus {
    #[default]
    #[serde(rename = "queued")]
    Queued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentProviderSwitchResponseMessagePayloadDeliveryStatus {
    #[default]
    #[serde(rename = "queued")]
    Queued,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponsePayloadTailscale {
    #[serde(deserialize_with = "crate::wire::required")]
    pub ip: Option<String>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub address: Option<String>,
    pub state: DaemonGetStatusResponsePayloadTailscaleState,
    #[serde(rename = "lockedBy", default, skip_serializing_if = "Option::is_none")]
    pub locked_by: Option<DaemonGetStatusResponsePayloadTailscaleLockedBy>,
    #[serde(
        rename = "mainIsSocket",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub main_is_socket: Option<True>,
    #[serde(
        rename = "disconnectsCurrentConnection",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub disconnects_current_connection: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponsePayloadExtraListenersItem {
    pub address: String,
    pub state: DaemonGetStatusResponsePayloadExtraListenersItemState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponsePayloadRelay {
    pub enabled: bool,
    pub endpoint: String,
    #[serde(rename = "publicEndpoint")]
    pub public_endpoint: String,
    #[serde(rename = "useTls")]
    pub use_tls: bool,
    #[serde(rename = "publicUseTls")]
    pub public_use_tls: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponsePayloadProvidersItem {
    pub provider: String,
    pub available: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonGetStatusResponsePayloadTerminalCleanupUnconfirmedItem {
    pub pid: Number,
    pub role: String,
    pub reason: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsVoiceModeLlm {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsVoiceModeTurnDetection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechSttSettingsLocalProvider {
    #[default]
    #[serde(rename = "local")]
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechSttSettingsOpenaiProvider {
    #[default]
    #[serde(rename = "openai")]
    Openai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechTtsSettingsLocalProvider {
    #[default]
    #[serde(rename = "local")]
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechTtsSettingsOpenaiProvider {
    #[default]
    #[serde(rename = "openai")]
    Openai,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadProjectConfigResponseMessagePayloadOption {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    pub ok: True,
    #[serde(deserialize_with = "crate::wire::required")]
    pub config: Option<PaseoConfigRaw>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub revision: Option<PaseoConfigRevision>,
    #[serde(
        rename = "hasUncommittedWorktreeSetupChanges",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub has_uncommitted_worktree_setup_changes: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadProjectConfigResponseMessagePayloadOption2 {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    pub ok: False,
    pub error: ProjectConfigRpcError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectConfigRpcErrorProjectNotFoundCode {
    #[default]
    #[serde(rename = "project_not_found")]
    ProjectNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectConfigRpcErrorInvalidProjectConfigCode {
    #[default]
    #[serde(rename = "invalid_project_config")]
    InvalidProjectConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectConfigRpcErrorStaleProjectConfigCode {
    #[default]
    #[serde(rename = "stale_project_config")]
    StaleProjectConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectConfigRpcErrorWriteFailedCode {
    #[default]
    #[serde(rename = "write_failed")]
    WriteFailed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteProjectConfigResponseMessagePayloadOption {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    pub ok: True,
    pub config: PaseoConfigRaw,
    pub revision: PaseoConfigRevision,
    #[serde(
        rename = "hasUncommittedWorktreeSetupChanges",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub has_uncommitted_worktree_setup_changes: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteProjectConfigResponseMessagePayloadOption2 {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    pub ok: False,
    pub error: ProjectConfigRpcError,
}

crate::wire::tagged_union! {
    pub enum SetAgentModeResponseMessagePayloadNotice by "type" {
        Info(Box<SetAgentModeResponseMessagePayloadNoticeInfo>) = "info",
        Warning(Box<SetAgentModeResponseMessagePayloadNoticeWarning>) = "warning",
        Error(Box<SetAgentModeResponseMessagePayloadNoticeError>) = "error",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceRecoveryStateRecoverableKind {
    #[default]
    #[serde(rename = "recoverable")]
    Recoverable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceRecoveryStateUnavailableKind {
    #[default]
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceArchiveInspectResponsePayloadResultsItem {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub warnings: Vec<WorkspaceArchiveWarning>,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WaitForFinishResponseMessagePayloadStatus {
    #[serde(rename = "idle")]
    Idle,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "permission")]
    Permission,
    #[serde(rename = "timeout")]
    Timeout,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloseItemsResponsePayloadAgentsItem {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "archivedAt")]
    pub archived_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloseItemsResponsePayloadFailedAgentsItem {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloseItemsResponsePayloadTerminalsItem {
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub success: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusResponsePayloadOption {
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "baseRefExact",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_exact: Option<Option<String>>,
    #[serde(
        rename = "comparisonBaseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub comparison_base_ref: Option<Option<String>>,
    #[serde(
        rename = "defaultBaseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub default_base_ref: Option<Option<String>>,
    #[serde(
        rename = "baseRefBranch",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_branch: Option<Option<CheckoutStatusResponsePayloadOptionBaseRefBranch>>,
    #[serde(
        rename = "upstreamRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub upstream_ref: Option<Option<String>>,
    #[serde(
        rename = "upstreamState",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub upstream_state: Option<CheckoutStatusResponsePayloadOptionUpstreamState>,
    #[serde(
        rename = "pullRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pull_remote: Option<Option<String>>,
    #[serde(
        rename = "pushRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub push_remote: Option<Option<String>>,
    #[serde(
        rename = "firstPushRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub first_push_remote: Option<Option<String>>,
    #[serde(
        rename = "worktreeRelativeCwd",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub worktree_relative_cwd: Option<Option<String>>,
    #[serde(rename = "forgeWeb", default, skip_serializing_if = "Option::is_none")]
    pub forge_web: Option<ForgeWeb>,
    #[serde(rename = "isGit")]
    pub is_git: False,
    #[serde(rename = "isPaseoOwnedWorktree")]
    pub is_paseo_owned_worktree: False,
    #[serde(rename = "repoRoot")]
    pub repo_root: (),
    #[serde(rename = "currentBranch")]
    pub current_branch: (),
    #[serde(rename = "isDirty")]
    pub is_dirty: (),
    #[serde(rename = "baseRef")]
    pub base_ref: (),
    #[serde(rename = "aheadBehind")]
    pub ahead_behind: (),
    #[serde(rename = "aheadOfOrigin")]
    pub ahead_of_origin: (),
    #[serde(rename = "behindOfOrigin")]
    pub behind_of_origin: (),
    #[serde(rename = "hasRemote")]
    pub has_remote: bool,
    #[serde(rename = "remoteUrl")]
    pub remote_url: (),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusResponsePayloadOption2 {
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "baseRefExact",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_exact: Option<Option<String>>,
    #[serde(
        rename = "comparisonBaseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub comparison_base_ref: Option<Option<String>>,
    #[serde(
        rename = "defaultBaseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub default_base_ref: Option<Option<String>>,
    #[serde(
        rename = "baseRefBranch",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_branch: Option<Option<CheckoutStatusResponsePayloadOptionBaseRefBranch>>,
    #[serde(
        rename = "upstreamRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub upstream_ref: Option<Option<String>>,
    #[serde(
        rename = "upstreamState",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub upstream_state: Option<CheckoutStatusResponsePayloadOptionUpstreamState>,
    #[serde(
        rename = "pullRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pull_remote: Option<Option<String>>,
    #[serde(
        rename = "pushRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub push_remote: Option<Option<String>>,
    #[serde(
        rename = "firstPushRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub first_push_remote: Option<Option<String>>,
    #[serde(
        rename = "worktreeRelativeCwd",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub worktree_relative_cwd: Option<Option<String>>,
    #[serde(rename = "forgeWeb", default, skip_serializing_if = "Option::is_none")]
    pub forge_web: Option<ForgeWeb>,
    #[serde(rename = "isGit")]
    pub is_git: True,
    #[serde(rename = "isPaseoOwnedWorktree")]
    pub is_paseo_owned_worktree: False,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "mainRepoRoot",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub main_repo_root: Option<Option<String>>,
    #[serde(rename = "currentBranch", deserialize_with = "crate::wire::required")]
    pub current_branch: Option<String>,
    #[serde(rename = "isDirty")]
    pub is_dirty: bool,
    #[serde(rename = "baseRef", deserialize_with = "crate::wire::required")]
    pub base_ref: Option<String>,
    #[serde(rename = "aheadBehind", deserialize_with = "crate::wire::required")]
    pub ahead_behind: Option<CheckoutStatusResponsePayloadOption2AheadBehind>,
    #[serde(rename = "aheadOfOrigin", deserialize_with = "crate::wire::required")]
    pub ahead_of_origin: Option<Number>,
    #[serde(rename = "behindOfOrigin", deserialize_with = "crate::wire::required")]
    pub behind_of_origin: Option<Number>,
    #[serde(rename = "hasRemote")]
    pub has_remote: bool,
    #[serde(rename = "remoteUrl", deserialize_with = "crate::wire::required")]
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusResponsePayloadOption3 {
    pub cwd: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub error: Option<CheckoutDiffGetResponsePayloadError>,
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(
        rename = "baseRefExact",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_exact: Option<Option<String>>,
    #[serde(
        rename = "comparisonBaseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub comparison_base_ref: Option<Option<String>>,
    #[serde(
        rename = "defaultBaseRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub default_base_ref: Option<Option<String>>,
    #[serde(
        rename = "baseRefBranch",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_ref_branch: Option<Option<CheckoutStatusResponsePayloadOptionBaseRefBranch>>,
    #[serde(
        rename = "upstreamRef",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub upstream_ref: Option<Option<String>>,
    #[serde(
        rename = "upstreamState",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub upstream_state: Option<CheckoutStatusResponsePayloadOptionUpstreamState>,
    #[serde(
        rename = "pullRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub pull_remote: Option<Option<String>>,
    #[serde(
        rename = "pushRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub push_remote: Option<Option<String>>,
    #[serde(
        rename = "firstPushRemote",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub first_push_remote: Option<Option<String>>,
    #[serde(
        rename = "worktreeRelativeCwd",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub worktree_relative_cwd: Option<Option<String>>,
    #[serde(rename = "forgeWeb", default, skip_serializing_if = "Option::is_none")]
    pub forge_web: Option<ForgeWeb>,
    #[serde(rename = "isGit")]
    pub is_git: True,
    #[serde(rename = "isPaseoOwnedWorktree")]
    pub is_paseo_owned_worktree: True,
    #[serde(rename = "repoRoot")]
    pub repo_root: String,
    #[serde(rename = "mainRepoRoot")]
    pub main_repo_root: String,
    #[serde(rename = "currentBranch", deserialize_with = "crate::wire::required")]
    pub current_branch: Option<String>,
    #[serde(rename = "isDirty")]
    pub is_dirty: bool,
    #[serde(rename = "baseRef")]
    pub base_ref: String,
    #[serde(rename = "aheadBehind", deserialize_with = "crate::wire::required")]
    pub ahead_behind: Option<CheckoutStatusResponsePayloadOption2AheadBehind>,
    #[serde(rename = "aheadOfOrigin", deserialize_with = "crate::wire::required")]
    pub ahead_of_origin: Option<Number>,
    #[serde(rename = "behindOfOrigin", deserialize_with = "crate::wire::required")]
    pub behind_of_origin: Option<Number>,
    #[serde(rename = "hasRemote")]
    pub has_remote: bool,
    #[serde(rename = "remoteUrl", deserialize_with = "crate::wire::required")]
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CheckoutStatusUpdatePayloadMain {
    Option(Box<CheckoutStatusResponsePayloadOption>),
    Option_(Box<CheckoutStatusResponsePayloadOption2>),
    Option__(Box<CheckoutStatusResponsePayloadOption3>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusUpdatePayloadMore {
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    #[serde(rename = "prStatus", default, skip_serializing_if = "Option::is_none")]
    pub pr_status: Option<CheckoutPrStatusResponsePayload>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusGithubAutoMergeRequest {
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "enabledAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub enabled_at: Option<Option<String>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "mergeMethod",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub merge_method: Option<Option<String>>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "enabledBy",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub enabled_by: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutPrStatusGithubRepository {
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "autoMergeAllowed",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_merge_allowed: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "mergeCommitAllowed",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub merge_commit_allowed: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "squashMergeAllowed",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub squash_merge_allowed: Option<bool>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "rebaseMergeAllowed",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub rebase_merge_allowed: Option<bool>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "viewerDefaultMergeMethod",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub viewer_default_merge_method: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponsePayloadFilesItem {
    pub path: String,
    #[serde(rename = "oldPath", default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    #[serde(rename = "isNew")]
    pub is_new: bool,
    #[serde(rename = "isDeleted")]
    pub is_deleted: bool,
    pub additions: Number,
    pub deletions: Number,
    pub hunks: Vec<CheckoutDiffGetResponsePayloadFilesItemHunksItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<CheckoutDiffGetResponsePayloadFilesItemStatus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponsePayloadError {
    pub code: CheckoutDiffGetResponsePayloadErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitsListResponsePayloadCommitsItem {
    pub sha: String,
    #[serde(rename = "shortSha")]
    pub short_sha: String,
    pub subject: String,
    #[serde(rename = "authorName")]
    pub author_name: String,
    #[serde(rename = "authorDate")]
    pub author_date: String,
    #[serde(rename = "isOnRemote")]
    pub is_on_remote: bool,
    #[serde(rename = "isOnBase", default, skip_serializing_if = "Option::is_none")]
    pub is_on_base: Option<bool>,
    pub files: Vec<CheckoutCommitsListResponsePayloadCommitsItemFilesItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetailsPipelineStagesItem {
    pub name: String,
    pub status: String,
    /// Paseo reads a missing value as `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jobs: Option<Vec<CheckoutCheckDetailsPipelineStagesItemJobsItem>>,
}

crate::wire::tagged_union! {
    pub enum PullRequestTimelineResponsePayloadItemsItem by "kind" {
        Review(Box<PullRequestTimelineResponsePayloadItemsItemReview>) = "review",
        Comment(Box<PullRequestTimelineResponsePayloadItemsItemComment>) = "comment",
    }
}

crate::wire::tagged_union! {
    pub enum PullRequestTimelineResponsePayloadError by "kind" {
        NotFound(Box<PullRequestTimelineResponsePayloadErrorNotFound>) = "not_found",
        Forbidden(Box<PullRequestTimelineResponsePayloadErrorForbidden>) = "forbidden",
        Unknown(Box<PullRequestTimelineResponsePayloadErrorUnknown>) = "unknown",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutSwitchBranchResponsePayloadSource {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "remote")]
    Remote,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashListResponsePayloadEntriesItem {
    pub index: i64,
    pub message: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub branch: Option<String>,
    #[serde(rename = "isPaseo")]
    pub is_paseo: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchSuggestionsResponsePayloadBranchDetailsItem {
    pub name: String,
    #[serde(rename = "committerDate")]
    pub committer_date: Number,
    #[serde(rename = "hasLocal", default, skip_serializing_if = "Option::is_none")]
    pub has_local: Option<bool>,
    #[serde(rename = "hasRemote", default, skip_serializing_if = "Option::is_none")]
    pub has_remote: Option<bool>,
    #[serde(
        rename = "localAhead",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub local_ahead: Option<i64>,
    #[serde(
        rename = "localBehind",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub local_behind: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectorySuggestionsResponsePayloadEntriesItem {
    pub path: String,
    pub kind: DirectorySuggestionsResponsePayloadEntriesItemKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeListResponsePayloadWorktreesItem {
    #[serde(rename = "worktreePath")]
    pub worktree_path: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(
        rename = "branchName",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub branch_name: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub head: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaseoWorktreeArchiveResponsePayloadDirectoryLeftBehind {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileExplorerResponsePayloadMode {
    #[serde(rename = "list")]
    List,
    #[serde(rename = "file")]
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileExplorerResponsePayloadDirectory {
    pub path: String,
    pub entries: Vec<FileExplorerResponsePayloadDirectoryEntriesItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileExplorerResponsePayloadFile {
    pub path: String,
    pub kind: FileExplorerResponsePayloadFileKind,
    pub encoding: FileExplorerResponsePayloadFileEncoding,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(rename = "mimeType", default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    pub size: Number,
    #[serde(rename = "modifiedAt")]
    pub modified_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileExplorerResponsePayloadKind {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "binary")]
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileVersionReadyStatus {
    #[default]
    #[serde(rename = "ready")]
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileVersionReadyKind {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "binary")]
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileVersionMissingStatus {
    #[default]
    #[serde(rename = "missing")]
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileVersionErrorStatus {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileWriteResultWrittenStatus {
    #[default]
    #[serde(rename = "written")]
    Written,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileWriteResultConflictStatus {
    #[default]
    #[serde(rename = "conflict")]
    Conflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileWriteResultErrorStatus {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectIconResponsePayloadIcon {
    pub data: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListAvailableProvidersResponsePayloadProvidersItem {
    pub provider: String,
    pub available: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub error: Option<Option<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationInspectionInstalledStatus {
    #[default]
    #[serde(rename = "installed")]
    Installed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationInspectionNotInstalledStatus {
    #[default]
    #[serde(rename = "not_installed")]
    NotInstalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationInspectionErrorStatus {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateCheckCurrentStatus {
    #[default]
    #[serde(rename = "current")]
    Current,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateCheckAvailableStatus {
    #[default]
    #[serde(rename = "available")]
    Available,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateCheckUnknownStatus {
    #[default]
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateCheckErrorStatus {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateOperationRunningStatus {
    #[default]
    #[serde(rename = "running")]
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateOperationSucceededStatus {
    #[default]
    #[serde(rename = "succeeded")]
    Succeeded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderInstallationUpdateOperationFailedStatus {
    #[default]
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryReportAvailable {
    pub status: UsageReportEntryReportAvailableStatus,
    #[serde(rename = "planLabel", default, skip_serializing_if = "Option::is_none")]
    pub plan_label: Option<String>,
    #[serde(
        rename = "observedAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub observed_at: Option<String>,
    pub windows: Vec<ProviderUsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balances: Option<Vec<ProviderUsageBalance>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<ProviderUsageDetail>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryReportUnavailable {
    pub status: UsageReportEntryReportUnavailableStatus,
    pub problem: UsageProblem,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryReportError {
    pub status: UsageReportEntryReportErrorStatus,
    pub error: String,
    #[serde(rename = "retryAt", default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryReportNotFetched {
    pub status: UsageReportEntryReportNotFetchedStatus,
}

crate::wire::tagged_union! {
    pub enum UsageReportEntryLoginErrorsItemReport by "status" {
        Unavailable(Box<UsageReportEntryLoginErrorsItemReportUnavailable>) = "unavailable",
        Error(Box<UsageReportEntryReportError>) = "error",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageProblemExpiredKind {
    #[default]
    #[serde(rename = "expired")]
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageProblemRejectedKind {
    #[default]
    #[serde(rename = "rejected")]
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageProblemNoQuotaKind {
    #[default]
    #[serde(rename = "no_quota")]
    NoQuota,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListCommandsResponsePayloadCommandsItem {
    pub name: String,
    pub description: String,
    #[serde(rename = "argumentHint")]
    pub argument_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ListCommandsResponsePayloadCommandsItemKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListTerminalsResponsePayloadTerminalsItem {
    #[serde(
        rename = "createdAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub created_at: Option<Option<String>>,
    #[serde(rename = "isScript", default, skip_serializing_if = "Option::is_none")]
    pub is_script: Option<bool>,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub activity: Option<Option<TerminalActivity>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalsChangedPayloadTerminalsItem {
    #[serde(
        rename = "createdAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub created_at: Option<Option<String>>,
    #[serde(rename = "isScript", default, skip_serializing_if = "Option::is_none")]
    pub is_script: Option<bool>,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub activity: Option<Option<TerminalActivity>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTerminalResponsePayloadTerminal {
    #[serde(
        rename = "createdAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub created_at: Option<Option<String>>,
    #[serde(rename = "isScript", default, skip_serializing_if = "Option::is_none")]
    pub is_script: Option<bool>,
    pub id: String,
    pub name: String,
    pub cwd: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub activity: Option<Option<TerminalActivity>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalResponsePayloadOption {
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub slot: i64,
    #[serde(
        rename = "subscriptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub subscription_id: Option<String>,
    pub error: (),
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeTerminalResponsePayloadOption2 {
    #[serde(rename = "terminalId")]
    pub terminal_id: String,
    pub error: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerminalAttentionRequiredPayloadReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "needs_input")]
    NeedsInput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNotificationOpenTargetOptionAgent {
    pub r#type: PluginNotificationOpenTargetOptionAgentType,
    #[serde(rename = "agentId")]
    pub agent_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNotificationOpenTargetOptionWorkspace {
    pub r#type: PluginNotificationOpenTargetOptionWorkspaceType,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginNotificationOpenTargetOptionScreen {
    pub r#type: PluginNotificationOpenTargetOptionScreenType,
    #[serde(rename = "screenId")]
    pub screen_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<IndexMap<String, String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleTargetAgentType {
    #[default]
    #[serde(rename = "agent")]
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleTargetNewAgentType {
    #[default]
    #[serde(rename = "new-agent")]
    NewAgent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleTargetNewAgentConfig {
    pub provider: String,
    pub cwd: String,
    #[serde(rename = "modeId", default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(
        rename = "thinkingOptionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thinking_option_id: Option<String>,
    #[serde(
        rename = "archiveOnFinish",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub archive_on_finish: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<ScheduleTargetNewAgentConfigIsolation>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        rename = "providerOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_options: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "featureValues",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub feature_values: Option<IndexMap<String, Value>>,
    #[serde(
        rename = "systemPrompt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub system_prompt: Option<String>,
    #[serde(
        rename = "mcpServers",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub mcp_servers: Option<IndexMap<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonUpdateProgressMessagePayloadPhase {
    #[serde(rename = "starting")]
    Starting,
    #[serde(rename = "downloading")]
    Downloading,
    #[serde(rename = "installing")]
    Installing,
    #[serde(rename = "complete")]
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSHelloMessageAuthPasswordKind {
    #[default]
    #[serde(rename = "password")]
    Password,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WSHelloMessageAuthLocalCredentialKind {
    #[default]
    #[serde(rename = "localCredential")]
    LocalCredential,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequestToolPolicyPreapprovedItemMcp {
    pub kind: HubExecutionAgentCreateRequestToolPolicyPreapprovedItemMcpKind,
    pub server: String,
    pub tool: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateRequestToolPolicyPreapprovedItemTool {
    pub kind: HubExecutionAgentCreateRequestToolPolicyPreapprovedItemToolKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateRequestMcpServersValueStdioType {
    #[default]
    #[serde(rename = "stdio")]
    Stdio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateRequestMcpServersValueHttpType {
    #[default]
    #[serde(rename = "http")]
    Http,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateRequestMcpServersValueSseType {
    #[default]
    #[serde(rename = "sse")]
    Sse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchDictationSttLocal {
    pub provider: SpeechSettingsPatchDictationSttLocalProvider,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub language: Option<Option<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchDictationSttOpenai {
    pub provider: SpeechSettingsPatchDictationSttOpenaiProvider,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "apiKey",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub api_key: Option<Option<String>>,
    #[serde(
        rename = "baseUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_url: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub language: Option<Option<String>>,
    #[serde(
        rename = "confidenceThreshold",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub confidence_threshold: Option<Option<Number>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchDictationSttOption {
    #[serde(deserialize_with = "crate::wire::required")]
    pub provider: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchDictationSttOption2 {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "apiKey",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub api_key: Option<Option<String>>,
    #[serde(
        rename = "baseUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_url: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub language: Option<Option<String>>,
    #[serde(
        rename = "confidenceThreshold",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub confidence_threshold: Option<Option<Number>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceModeTtsLocal {
    pub provider: SpeechSettingsPatchVoiceModeTtsLocalProvider,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "speakerId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub speaker_id: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub speed: Option<Option<Number>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceModeTtsOpenai {
    pub provider: SpeechSettingsPatchVoiceModeTtsOpenaiProvider,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "apiKey",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub api_key: Option<Option<String>>,
    #[serde(
        rename = "baseUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_url: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub voice: Option<Option<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceModeTtsOption {
    #[serde(deserialize_with = "crate::wire::required")]
    pub provider: Option<String>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechSettingsPatchVoiceModeTtsOption2 {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        rename = "apiKey",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub api_key: Option<Option<String>>,
    #[serde(
        rename = "baseUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub base_url: Option<Option<String>>,
    #[serde(
        rename = "speakerId",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub speaker_id: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub speed: Option<Option<Number>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub voice: Option<Option<String>>,
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceCreateRequestSourceDirectoryKind {
    #[default]
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceCreateRequestSourceManagedDirectoryKind {
    #[default]
    #[serde(rename = "managed_directory")]
    ManagedDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceCreateRequestSourceWorktreeKind {
    #[default]
    #[serde(rename = "worktree")]
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceCreateRequestSourceWorktreeAction {
    #[serde(rename = "branch-off")]
    BranchOff,
    #[serde(rename = "checkout")]
    Checkout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalInputMessageInputType {
    #[default]
    #[serde(rename = "input")]
    Input,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalInputMessageResizeType {
    #[default]
    #[serde(rename = "resize")]
    Resize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerminalInputMessageResizeIntent {
    #[serde(rename = "claim")]
    Claim,
    #[serde(rename = "update")]
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalInputMessageMouseType {
    #[default]
    #[serde(rename = "mouse")]
    Mouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerminalInputMessageMouseAction {
    #[serde(rename = "down")]
    Down,
    #[serde(rename = "up")]
    Up,
    #[serde(rename = "move")]
    Move,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalInputMessagePaletteType {
    #[default]
    #[serde(rename = "palette")]
    Palette,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerminalInputMessagePaletteIntent {
    #[serde(rename = "claim")]
    Claim,
    #[serde(rename = "update")]
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCreateRequestTargetSelfType {
    #[default]
    #[serde(rename = "self")]
    Self_,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCreateRequestTargetAgentType {
    #[default]
    #[serde(rename = "agent")]
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ScheduleCreateRequestTargetNewAgentType {
    #[default]
    #[serde(rename = "new-agent")]
    NewAgent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalid {
    pub code: HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalidCode,
    pub provider: String,
    pub issues: Vec<HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalidIssuesItem>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateResponsePayloadErrorToolPolicyUnsupported {
    pub code: HubExecutionAgentCreateResponsePayloadErrorToolPolicyUnsupportedCode,
    pub provider: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateResponsePayloadErrorCreateFailed {
    pub code: HubExecutionAgentCreateResponsePayloadErrorCreateFailedCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailShellType {
    #[default]
    #[serde(rename = "shell")]
    Shell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailReadType {
    #[default]
    #[serde(rename = "read")]
    Read,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailEditType {
    #[default]
    #[serde(rename = "edit")]
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailWriteType {
    #[default]
    #[serde(rename = "write")]
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailSearchType {
    #[default]
    #[serde(rename = "search")]
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadDetailSearchToolName {
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "grep")]
    Grep,
    #[serde(rename = "glob")]
    Glob,
    #[serde(rename = "web_search")]
    WebSearch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailSearchWebResultsItem {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadDetailSearchMode {
    #[serde(rename = "content")]
    Content,
    #[serde(rename = "files_with_matches")]
    FilesWithMatches,
    #[serde(rename = "count")]
    Count,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailFetchType {
    #[default]
    #[serde(rename = "fetch")]
    Fetch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailSubAgentType {
    #[default]
    #[serde(rename = "sub_agent")]
    SubAgent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailSubAgentActionsItem {
    pub index: i64,
    #[serde(rename = "toolName")]
    pub tool_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailPlainTextType {
    #[default]
    #[serde(rename = "plain_text")]
    PlainText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentPermissionRequestPayloadDetailPlainTextIcon {
    #[serde(rename = "wrench")]
    Wrench,
    #[serde(rename = "square_terminal")]
    SquareTerminal,
    #[serde(rename = "eye")]
    Eye,
    #[serde(rename = "pencil")]
    Pencil,
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "bot")]
    Bot,
    #[serde(rename = "sparkles")]
    Sparkles,
    #[serde(rename = "brain")]
    Brain,
    #[serde(rename = "mic_vocal")]
    MicVocal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailPlanType {
    #[default]
    #[serde(rename = "plan")]
    Plan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentPermissionRequestPayloadDetailUnknownType {
    #[default]
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentPermissionRequestPayloadDetailUnknownInput {
    Null(()),
    Bool(bool),
    Number(Number),
    Text(String),
    List(Vec<Value>),
    Option(Box<AgentPermissionRequestPayloadDetailUnknownInputOption>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStreamEventPayloadAttentionRequiredNotificationData {
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub reason: AgentStreamEventPayloadAttentionRequiredNotificationDataReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadOptionRunningType {
    #[default]
    #[serde(rename = "tool_call")]
    ToolCall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadOptionRunningStatus {
    #[default]
    #[serde(rename = "running")]
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadOptionCompletedStatus {
    #[default]
    #[serde(rename = "completed")]
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadOptionFailedStatus {
    #[default]
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentTimelineItemPayloadOptionFailedError {
    Bool(bool),
    Number(Number),
    Text(String),
    List(Vec<Value>),
    Option(Box<AgentTimelineItemPayloadOptionFailedErrorOption>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentTimelineItemPayloadOptionCanceledStatus {
    #[default]
    #[serde(rename = "canceled")]
    Canceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTimelineItemPayloadTodoItemsItemStatus {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "in_progress")]
    InProgress,
    #[serde(rename = "completed")]
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentUpdateMessagePayloadUpsertKind {
    #[default]
    #[serde(rename = "upsert")]
    Upsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AgentUpdateMessagePayloadRemoveKind {
    #[default]
    #[serde(rename = "remove")]
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceUpdateMessagePayloadUpsertKind {
    #[default]
    #[serde(rename = "upsert")]
    Upsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceUpdateMessagePayloadRemoveKind {
    #[default]
    #[serde(rename = "remove")]
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceLabelListResponsePayloadSyncMode {
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "changes")]
    Changes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabelListResponsePayloadSyncRemovalsItem {
    pub name: String,
    pub seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelUpdatePayloadUpsertKind {
    #[default]
    #[serde(rename = "upsert")]
    Upsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLabelUpdatePayloadRemoveKind {
    #[default]
    #[serde(rename = "remove")]
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectUpdateMessagePayloadUpsertKind {
    #[default]
    #[serde(rename = "upsert")]
    Upsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProjectUpdateMessagePayloadRemoveKind {
    #[default]
    #[serde(rename = "remove")]
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectListResponseMessagePayloadSyncMode {
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "changes")]
    Changes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectListResponseMessagePayloadSyncReason {
    #[serde(rename = "no_cursor")]
    NoCursor,
    #[serde(rename = "generation_changed")]
    GenerationChanged,
    #[serde(rename = "cursor_expired")]
    CursorExpired,
    #[serde(rename = "changes_too_large")]
    ChangesTooLarge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectListResponseMessagePayloadSyncRemovalsItem {
    pub id: String,
    pub seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceSetupProgressMessagePayloadBlockedSourceKind {
    #[default]
    #[serde(rename = "change_request")]
    ChangeRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceSetupSnapshotDetailCommandsItemStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesResponsePayloadSuccessStatus {
    #[default]
    #[serde(rename = "success")]
    Success,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesResponsePayloadUnavailableStatus {
    #[default]
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesResponsePayloadUnavailableReason {
    #[default]
    #[serde(rename = "gh_missing")]
    GhMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesResponsePayloadUnauthenticatedStatus {
    #[default]
    #[serde(rename = "unauthenticated")]
    Unauthenticated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceGithubSearchRepositoriesResponsePayloadErrorStatus {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTimelineSearchResponseMessagePayloadLocationsItemRole {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "assistant")]
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSubagentTimelineResponseMessagePayloadRowsItemSourceSeqRangesItem {
    #[serde(rename = "startSeq")]
    pub start_seq: i64,
    #[serde(rename = "endSeq")]
    pub end_seq: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentUpdateMessagePayloadUpsertKind {
    #[default]
    #[serde(rename = "upsert")]
    Upsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentUpdateMessagePayloadTimelineKind {
    #[default]
    #[serde(rename = "timeline")]
    Timeline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProviderSubagentUpdateMessagePayloadRemoveKind {
    #[default]
    #[serde(rename = "remove")]
    Remove,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncResponseMessagePayloadSnapshotItemsItem {
    pub seq: i64,
    pub value: QueuedAgentMessagePayload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentQueueSyncResponseMessagePayloadSnapshotMeta {
    pub held: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshotItemsItem {
    pub seq: i64,
    pub value: ArchivedWorkspaceHeadItem,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAgentHeadSyncResponseMessagePayloadSnapshotItemsItem {
    pub seq: i64,
    pub value: ArchivedAgentHeadItem,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentAttentionRequiredMessagePayloadNotificationData {
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(
        rename = "workspaceId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub workspace_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub reason: AgentAttentionRequiredMessagePayloadNotificationDataReason,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceGitRuntimeAheadBehind {
    pub ahead: Number,
    pub behind: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceGithubRuntimePullRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<Number>,
    pub url: String,
    pub title: String,
    pub state: String,
    #[serde(rename = "baseRefName")]
    pub base_ref_name: String,
    #[serde(rename = "headRefName")]
    pub head_ref_name: String,
    #[serde(rename = "isMerged")]
    pub is_merged: bool,
    #[serde(rename = "isDraft", default, skip_serializing_if = "Option::is_none")]
    pub is_draft: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<CreationSnapshotWorkspaceGithubRuntimePullRequestMergeable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItem>>,
    #[serde(
        rename = "checksStatus",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub checks_status: Option<CreationSnapshotWorkspaceGithubRuntimePullRequestChecksStatus>,
    #[serde(
        rename = "reviewDecision",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub review_decision:
        Option<Option<CreationSnapshotWorkspaceGithubRuntimePullRequestReviewDecision>>,
    #[serde(rename = "repoOwner", default, skip_serializing_if = "Option::is_none")]
    pub repo_owner: Option<String>,
    #[serde(rename = "repoName", default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub github: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceGithubRuntimeError {
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonGetStatusResponsePayloadTailscaleState {
    #[serde(rename = "unavailable")]
    Unavailable,
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "waiting")]
    Waiting,
    #[serde(rename = "on")]
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonGetStatusResponsePayloadTailscaleLockedBy {
    #[serde(rename = "main")]
    Main,
    #[serde(rename = "launch")]
    Launch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DaemonGetStatusResponsePayloadExtraListenersItemState {
    #[serde(rename = "waiting")]
    Waiting,
    #[serde(rename = "listening")]
    Listening,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModeResponseMessagePayloadNoticeInfo {
    pub r#type: SetAgentModeResponseMessagePayloadNoticeInfoType,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModeResponseMessagePayloadNoticeWarning {
    pub r#type: SetAgentModeResponseMessagePayloadNoticeWarningType,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAgentModeResponseMessagePayloadNoticeError {
    pub r#type: SetAgentModeResponseMessagePayloadNoticeErrorType,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusResponsePayloadOptionBaseRefBranch {
    pub branch: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub remote: Option<String>,
    #[serde(rename = "isCurrent")]
    pub is_current: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutStatusResponsePayloadOptionUpstreamState {
    #[serde(rename = "tracked")]
    Tracked,
    #[serde(rename = "none")]
    None,
    #[serde(rename = "gone")]
    Gone,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutStatusResponsePayloadOption2AheadBehind {
    pub ahead: Number,
    pub behind: Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponsePayloadFilesItemHunksItem {
    #[serde(rename = "oldStart")]
    pub old_start: Number,
    #[serde(rename = "oldCount")]
    pub old_count: Number,
    #[serde(rename = "newStart")]
    pub new_start: Number,
    #[serde(rename = "newCount")]
    pub new_count: Number,
    pub lines: Vec<CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutDiffGetResponsePayloadFilesItemStatus {
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "too_large")]
    TooLarge,
    #[serde(rename = "binary")]
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutDiffGetResponsePayloadErrorCode {
    #[serde(rename = "NOT_GIT_REPO")]
    NOTGITREPO,
    #[serde(rename = "NOT_ALLOWED")]
    NOTALLOWED,
    #[serde(rename = "MERGE_CONFLICT")]
    MERGECONFLICT,
    #[serde(rename = "UNKNOWN")]
    UNKNOWN,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCommitsListResponsePayloadCommitsItemFilesItem {
    pub path: String,
    pub additions: Number,
    pub deletions: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<CheckoutCommitsListResponsePayloadCommitsItemFilesItemStatus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutCheckDetailsPipelineStagesItemJobsItem {
    pub id: Number,
    pub name: String,
    pub stage: String,
    pub status: String,
    #[serde(rename = "rawStatus", default, skip_serializing_if = "Option::is_none")]
    pub raw_status: Option<String>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub url: Option<Option<String>>,
    /// Paseo reads a missing value as `false`.
    #[serde(
        rename = "allowFailure",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub allow_failure: Option<bool>,
    /// Paseo reads a missing value as `null`.
    #[serde(
        rename = "durationSeconds",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub duration_seconds: Option<Option<Number>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayloadItemsItemReview {
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: PullRequestTimelineResponsePayloadItemsItemReviewKind,
    /// Paseo reads a missing value as `"unknown"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(
        rename = "authorUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub author_url: Option<Option<String>>,
    #[serde(
        rename = "avatarUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub avatar_url: Option<Option<String>>,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Paseo reads a missing value as `0`.
    #[serde(rename = "createdAt", default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<Number>,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Paseo reads a missing value as `"commented"`.
    #[serde(
        rename = "reviewState",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub review_state: Option<PullRequestTimelineResponsePayloadItemsItemReviewReviewState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayloadItemsItemComment {
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: PullRequestTimelineResponsePayloadItemsItemCommentKind,
    /// Paseo reads a missing value as `"unknown"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(
        rename = "authorUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub author_url: Option<Option<String>>,
    #[serde(
        rename = "avatarUrl",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::wire::maybe_null"
    )]
    pub avatar_url: Option<Option<String>>,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Paseo reads a missing value as `0`.
    #[serde(rename = "createdAt", default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<Number>,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(rename = "reviewId", default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    #[serde(rename = "threadId", default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(
        rename = "threadIsResolved",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub thread_is_resolved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<PullRequestTimelineResponsePayloadItemsItemCommentLocation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayloadErrorNotFound {
    pub kind: PullRequestTimelineResponsePayloadErrorNotFoundKind,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayloadErrorForbidden {
    pub kind: PullRequestTimelineResponsePayloadErrorForbiddenKind,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayloadErrorUnknown {
    pub kind: PullRequestTimelineResponsePayloadErrorUnknownKind,
    /// Paseo reads a missing value as `""`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DirectorySuggestionsResponsePayloadEntriesItemKind {
    #[serde(rename = "file")]
    File,
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileExplorerResponsePayloadDirectoryEntriesItem {
    pub name: String,
    pub path: String,
    pub kind: FileExplorerResponsePayloadDirectoryEntriesItemKind,
    pub size: Number,
    #[serde(rename = "modifiedAt")]
    pub modified_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileExplorerResponsePayloadFileKind {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "binary")]
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileExplorerResponsePayloadFileEncoding {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "base64")]
    Base64,
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageReportEntryReportAvailableStatus {
    #[default]
    #[serde(rename = "available")]
    Available,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageReportEntryReportUnavailableStatus {
    #[default]
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageReportEntryReportErrorStatus {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageReportEntryReportNotFetchedStatus {
    #[default]
    #[serde(rename = "not_fetched")]
    NotFetched,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReportEntryLoginErrorsItemReportUnavailable {
    pub status: UsageReportEntryLoginErrorsItemReportUnavailableStatus,
    pub problem: UsageProblem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListCommandsResponsePayloadCommandsItemKind {
    #[serde(rename = "command")]
    Command,
    #[serde(rename = "skill")]
    Skill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginNotificationOpenTargetOptionAgentType {
    #[default]
    #[serde(rename = "agent")]
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginNotificationOpenTargetOptionWorkspaceType {
    #[default]
    #[serde(rename = "workspace")]
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PluginNotificationOpenTargetOptionScreenType {
    #[default]
    #[serde(rename = "screen")]
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScheduleTargetNewAgentConfigIsolation {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "worktree")]
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateRequestToolPolicyPreapprovedItemMcpKind {
    #[default]
    #[serde(rename = "mcp")]
    Mcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateRequestToolPolicyPreapprovedItemToolKind {
    #[default]
    #[serde(rename = "tool")]
    Tool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechSettingsPatchDictationSttLocalProvider {
    #[default]
    #[serde(rename = "local")]
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechSettingsPatchDictationSttOpenaiProvider {
    #[default]
    #[serde(rename = "openai")]
    Openai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechSettingsPatchVoiceModeTtsLocalProvider {
    #[default]
    #[serde(rename = "local")]
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SpeechSettingsPatchVoiceModeTtsOpenaiProvider {
    #[default]
    #[serde(rename = "openai")]
    Openai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalidCode {
    #[default]
    #[serde(rename = "provider_options_invalid")]
    ProviderOptionsInvalid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalidIssuesItem {
    pub path:
        Vec<HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalidIssuesItemPathItem>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateResponsePayloadErrorToolPolicyUnsupportedCode {
    #[default]
    #[serde(rename = "tool_policy_unsupported")]
    ToolPolicyUnsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HubExecutionAgentCreateResponsePayloadErrorCreateFailedCode {
    #[default]
    #[serde(rename = "create_failed")]
    CreateFailed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentPermissionRequestPayloadDetailUnknownInputOption {
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentStreamEventPayloadAttentionRequiredNotificationDataReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "permission")]
    Permission,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTimelineItemPayloadOptionFailedErrorOption {
    /// Fields this version does not know, kept as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentAttentionRequiredMessagePayloadNotificationDataReason {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "permission")]
    Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceGithubRuntimePullRequestMergeable {
    #[serde(rename = "MERGEABLE")]
    MERGEABLE,
    #[serde(rename = "CONFLICTING")]
    CONFLICTING,
    #[serde(rename = "UNKNOWN")]
    UNKNOWN,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItem {
    pub name: String,
    pub status: CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItemStatus,
    #[serde(deserialize_with = "crate::wire::required")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traits: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceGithubRuntimePullRequestChecksStatus {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "success")]
    Success,
    #[serde(rename = "failure")]
    Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceGithubRuntimePullRequestReviewDecision {
    #[serde(rename = "approved")]
    Approved,
    #[serde(rename = "changes_requested")]
    ChangesRequested,
    #[serde(rename = "pending")]
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModeResponseMessagePayloadNoticeInfoType {
    #[default]
    #[serde(rename = "info")]
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModeResponseMessagePayloadNoticeWarningType {
    #[default]
    #[serde(rename = "warning")]
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SetAgentModeResponseMessagePayloadNoticeErrorType {
    #[default]
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItem {
    pub r#type: CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemType,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemTokensItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutCommitsListResponsePayloadCommitsItemFilesItemStatus {
    #[serde(rename = "added")]
    Added,
    #[serde(rename = "modified")]
    Modified,
    #[serde(rename = "deleted")]
    Deleted,
    #[serde(rename = "renamed")]
    Renamed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineResponsePayloadItemsItemReviewKind {
    #[default]
    #[serde(rename = "review")]
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PullRequestTimelineResponsePayloadItemsItemReviewReviewState {
    #[serde(rename = "approved")]
    Approved,
    #[serde(rename = "changes_requested")]
    ChangesRequested,
    #[serde(rename = "commented")]
    Commented,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineResponsePayloadItemsItemCommentKind {
    #[default]
    #[serde(rename = "comment")]
    Comment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestTimelineResponsePayloadItemsItemCommentLocation {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Number>,
    #[serde(rename = "startLine", default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<Number>,
    #[serde(rename = "threadId", default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(
        rename = "isResolved",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_resolved: Option<bool>,
    #[serde(
        rename = "isOutdated",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub is_outdated: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineResponsePayloadErrorNotFoundKind {
    #[default]
    #[serde(rename = "not_found")]
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineResponsePayloadErrorForbiddenKind {
    #[default]
    #[serde(rename = "forbidden")]
    Forbidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PullRequestTimelineResponsePayloadErrorUnknownKind {
    #[default]
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileExplorerResponsePayloadDirectoryEntriesItemKind {
    #[serde(rename = "file")]
    File,
    #[serde(rename = "directory")]
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UsageReportEntryLoginErrorsItemReportUnavailableStatus {
    #[default]
    #[serde(rename = "unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HubExecutionAgentCreateResponsePayloadErrorProviderOptionsInvalidIssuesItemPathItem {
    Text(String),
    Number(Number),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItemStatus {
    #[serde(rename = "success")]
    Success,
    #[serde(rename = "failure")]
    Failure,
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "skipped")]
    Skipped,
    #[serde(rename = "cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemType {
    #[serde(rename = "add")]
    Add,
    #[serde(rename = "remove")]
    Remove,
    #[serde(rename = "context")]
    Context,
    #[serde(rename = "header")]
    Header,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemTokensItem {
    pub text: String,
    #[serde(deserialize_with = "crate::wire::required")]
    pub style: Option<String>,
}
