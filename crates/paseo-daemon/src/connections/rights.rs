//! What a client may do, and what each message needs for that. A client can ask for fewer rights
//! than its user has, for example to only look.

use Need::{All, Any};
use paseo_protocol::{
    DaemonPermission as Permission, SessionInboundMessage as Request,
    SessionOutboundMessage as Answer,
};

/// In the order in which clients see them.
const EVERY: [Permission; 9] = [
    Permission::DaemonRead,
    Permission::DaemonManage,
    Permission::TunnelManage,
    Permission::AccessManage,
    Permission::WorkspaceRead,
    Permission::WorkspaceWrite,
    Permission::WorkspaceManage,
    Permission::AutomationManage,
    Permission::HubExecute,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rights(Vec<Permission>);

enum Need {
    /// One of these is enough. Without any, everybody may.
    Any(&'static [Permission]),
    All(&'static [Permission]),
}

impl Rights {
    /// The rights of the user, who may do everything.
    pub fn owner() -> Self {
        Self(EVERY.into())
    }

    /// Only those that are asked for too.
    pub fn limited_to(mut self, asked: &[Permission]) -> Self {
        self.0.retain(|permission| asked.contains(permission));
        self
    }

    pub fn list(&self) -> &[Permission] {
        &self.0
    }

    pub fn has(&self, permission: Permission) -> bool {
        self.0.contains(&permission)
    }

    /// Whether the daemon's own files are open to this client, apart from its secrets.
    pub fn reach_daemon_files(&self) -> bool {
        self.has(Permission::DaemonManage) && self.has(Permission::AccessManage)
    }

    pub fn allow_request(&self, request: &Request) -> bool {
        self.meet(&needed_to_ask(request))
    }

    pub fn allow_answer(&self, answer: &Answer) -> bool {
        self.meet(&needed_to_hear(answer))
    }

    fn meet(&self, need: &Need) -> bool {
        match need {
            Any([]) => true,
            Any(some) => some.iter().any(|one| self.has(*one)),
            All(some) => some.iter().all(|one| self.has(*one)),
        }
    }
}

// Both lists name every message, so that a new one does not compile until it has its rights.

fn needed_to_ask(request: &Request) -> Need {
    match request {
        Request::DaemonClientsListRequest(_)
        | Request::McpServerAccessListRequest(_)
        | Request::McpServerTokensCreateRequest(_)
        | Request::McpServerCredentialsRevokeRequest(_)
        | Request::McpServerApprovalsDecideRequest(_)
        | Request::McpServerApprovalCodesCreateRequest(_)
        | Request::DaemonGetPairingOfferRequest(_)
        | Request::HubManagementDaemonPermissionsUpdateRequest(_) => {
            Any(&[Permission::AccessManage])
        }
        Request::HostsListRequest(_)
        | Request::DaemonGetStatusRequest(_)
        | Request::DiagnosticsRequest(_)
        | Request::AgentSkillsGetStatusRequest(_)
        | Request::GetDaemonConfigRequest(_)
        | Request::ListProviderModelsRequest(_)
        | Request::ListProviderModesRequest(_)
        | Request::ListProviderFeaturesRequest(_)
        | Request::ListAvailableProvidersRequest(_)
        | Request::ProviderDiagnosticRequest(_)
        | Request::ProviderInstallationInspectRequest(_)
        | Request::ProviderInstallationCheckUpdatesRequest(_)
        | Request::ProviderInstallationUpdateSubscribeRequest(_)
        | Request::ProviderUsageListRequest(_)
        | Request::UsageListReportsRequest(_)
        | Request::Ping(_)
        | Request::ListCommandsRequest(_)
        | Request::SpeechLocalModelsListRequest(_) => Any(&[Permission::DaemonRead]),
        Request::HostsAddRequest(_)
        | Request::HostsUpdateRequest(_)
        | Request::HostsRemoveRequest(_)
        | Request::TunnelExposureOpenRequest(_)
        | Request::TunnelExposureCloseRequest(_)
        | Request::HubManagementDaemonConnectRequest(_)
        | Request::HubManagementDaemonGetStatusRequest(_)
        | Request::HubManagementDaemonDisconnectRequest(_)
        | Request::WorkspaceScriptTunnelOpenRequest(_)
        | Request::WorkspaceScriptTunnelCloseRequest(_) => Any(&[Permission::TunnelManage]),
        Request::HostsLinkOpenRequest(_)
        | Request::HostsLinkAckRequest(_)
        | Request::HostsRouteOpenRequest(_)
        | Request::HostsRouteFrameRequest(_)
        | Request::HostsRouteCloseRequest(_)
        | Request::SubscriptionReleaseRequest(_) => Any(&[]),
        Request::TunnelProvidersListRequest(_)
        | Request::TunnelExposuresListRequest(_)
        | Request::McpServerGetStatusRequest(_) => {
            Any(&[Permission::DaemonRead, Permission::TunnelManage])
        }
        Request::McpServerConfigureRequest(_) => {
            Any(&[Permission::TunnelManage, Permission::AccessManage])
        }
        Request::NetworkTunnelCreateTicketRequest(_)
        | Request::BrowserHostRegisterRequest(_)
        | Request::BrowserAutomationExecuteResponse(_)
        | Request::VoiceAudioChunk(_)
        | Request::AbortRequest(_)
        | Request::AudioPlayed(_)
        | Request::DeleteAgentRequest(_)
        | Request::UpdateAgentRequest(_)
        | Request::AgentMetadataUpdateRequest(_)
        | Request::WorkspaceBaseBranchSetRequest(_)
        | Request::SetVoiceMode(_)
        | Request::AgentProviderSwitchRequest(_)
        | Request::AgentTimelineAppendRequest(_)
        | Request::WriteProjectConfigRequest(_)
        | Request::DictationStreamStart(_)
        | Request::DictationStreamChunk(_)
        | Request::DictationStreamFinish(_)
        | Request::DictationStreamCancel(_)
        | Request::ResumeAgentRequest(_)
        | Request::ImportAgentRequest(_)
        | Request::RefreshAgentRequest(_)
        | Request::AgentProviderSubagentsArchiveRequest(_)
        | Request::SetAgentModeRequest(_)
        | Request::SetAgentModelRequest(_)
        | Request::SetAgentThinkingRequest(_)
        | Request::SetAgentFeatureRequest(_)
        | Request::AgentDetachRequest(_)
        | Request::AgentRewindRequest(_)
        | Request::AgentPermissionResponse(_)
        | Request::CheckoutCommitRequest(_)
        | Request::CheckoutMergeRequest(_)
        | Request::CheckoutMergeFromBaseRequest(_)
        | Request::CheckoutPullRequest(_)
        | Request::CheckoutPushRequest(_)
        | Request::CheckoutDiscardChangesRequest(_)
        | Request::CheckoutPrCreateRequest(_)
        | Request::CheckoutPrMergeRequest(_)
        | Request::CheckoutForgeSetAutoMergeRequest(_)
        | Request::CheckoutGithubSetAutoMergeRequest(_)
        | Request::CheckoutSwitchBranchRequest(_)
        | Request::CheckoutRenameBranchRequest(_)
        | Request::StashSaveRequest(_)
        | Request::StashPopRequest(_)
        | Request::WorkspaceSetupRunRequest(_)
        | Request::OpenInEditorRequest(_)
        | Request::WorkspaceClearAttentionRequest(_)
        | Request::WorkspaceMarkUnreadRequest(_)
        | Request::FsFileWriteRequest(_)
        | Request::FsEntryCreateRequest(_)
        | Request::FsEntryRenameRequest(_)
        | Request::FsEntryDuplicateRequest(_)
        | Request::FsEntryDeleteRequest(_)
        | Request::FileUploadRequest(_)
        | Request::ClearAgentAttention(_)
        | Request::CreateTerminalRequest(_)
        | Request::TerminalRenameRequest(_)
        | Request::StartWorkspaceScriptRequest(_)
        | Request::WorkspaceScriptStartRequest(_)
        | Request::WorkspaceScriptStopRequest(_)
        | Request::TerminalInput(_)
        | Request::KillTerminalRequest(_)
        | Request::ChatCreate(_)
        | Request::ChatDelete(_)
        | Request::ChatPost(_) => Any(&[Permission::WorkspaceWrite]),
        Request::SessionEventsSetSubscriptionRequest(_) => Any(&[
            Permission::WorkspaceRead,
            Permission::DaemonRead,
            Permission::HubExecute,
        ]),
        Request::HubExecutionAgentCreateRequest(_)
        | Request::HubExecutionAgentValidateRequest(_)
        | Request::HubExecutionControlRequest(_) => Any(&[Permission::HubExecute]),
        Request::FetchAgentsRequest(_)
        | Request::FetchWorkspacesRequest(_)
        | Request::FetchWorkspaceRequest(_)
        | Request::ProjectListRequest(_)
        | Request::FetchAgentRequest(_)
        | Request::WorkspaceRecoveryInspectRequest(_)
        | Request::WorkspaceArchiveListRequest(_)
        | Request::WorkspaceArchiveInspectRequest(_)
        | Request::FetchAgentTimelineRequest(_)
        | Request::WorkspaceArchiveSyncRequest(_)
        | Request::AgentTimelineSetSubscriptionRequest(_) => {
            Any(&[Permission::WorkspaceRead, Permission::HubExecute])
        }
        Request::FetchAgentHistoryRequest(_)
        | Request::FetchRecentProviderSessionsRequest(_)
        | Request::ProjectSuggestionsRequest(_)
        | Request::WorkspaceLabelListRequest(_)
        | Request::WorkspaceLabelDeleteInspectRequest(_)
        | Request::WaitForFinishRequest(_)
        | Request::ReadProjectConfigRequest(_)
        | Request::AgentTimelineSearchRequest(_)
        | Request::AgentTimelineListPromptsRequest(_)
        | Request::AgentProviderSubagentsListRequest(_)
        | Request::AgentBackgroundWorkListRequest(_)
        | Request::AgentQueueSyncRequest(_)
        | Request::AgentArchiveSyncRequest(_)
        | Request::AgentProviderSubagentsTimelineGetRequest(_)
        | Request::AgentForkContextRequest(_)
        | Request::DiffSubscribeRequest(_)
        | Request::DiffUnsubscribeRequest(_)
        | Request::CheckoutStatusRequest(_)
        | Request::CheckoutDiffGetRequest(_)
        | Request::SubscribeCheckoutDiffRequest(_)
        | Request::UnsubscribeCheckoutDiffRequest(_)
        | Request::CheckoutRefreshRequest(_)
        | Request::CheckoutCommitsListRequest(_)
        | Request::CheckoutWorktreesListRequest(_)
        | Request::CheckoutCommitsFileDiffRequest(_)
        | Request::CheckoutForgeGetCheckDetailsRequest(_)
        | Request::CheckoutGithubGetCheckDetailsRequest(_)
        | Request::CheckoutPrStatusRequest(_)
        | Request::PullRequestTimelineRequest(_)
        | Request::StashListRequest(_)
        | Request::ValidateBranchRequest(_)
        | Request::BranchSuggestionsRequest(_)
        | Request::ForgeSearchRequest(_)
        | Request::GithubSearchRequest(_)
        | Request::DirectorySuggestionsRequest(_)
        | Request::PaseoWorktreeListRequest(_)
        | Request::WorkspaceSetupStatusRequest(_)
        | Request::WorkspaceSetupSubscribeRequest(_)
        | Request::ListAvailableEditorsRequest(_)
        | Request::WorkspaceGithubSearchRepositoriesRequest(_)
        | Request::CreationSubscribeRequest(_)
        | Request::FileExplorerRequest(_)
        | Request::FsFileSubscribeRequest(_)
        | Request::FsFileUnsubscribeRequest(_)
        | Request::ProjectIconRequest(_)
        | Request::ProjectIconGetRequest(_)
        | Request::FileDownloadTokenRequest(_)
        | Request::ClientHeartbeat(_)
        | Request::RegisterPushToken(_)
        | Request::PushUnregisterRequest(_)
        | Request::ListTerminalsRequest(_)
        | Request::SubscribeTerminalsRequest(_)
        | Request::UnsubscribeTerminalsRequest(_)
        | Request::WorkspaceScriptListRequest(_)
        | Request::SubscribeTerminalRequest(_)
        | Request::UnsubscribeTerminalRequest(_)
        | Request::CaptureTerminalRequest(_)
        | Request::ChatList(_)
        | Request::ChatInspect(_)
        | Request::ChatRead(_)
        | Request::ChatWait(_) => Any(&[Permission::WorkspaceRead]),
        Request::ArchiveAgentRequest(_)
        | Request::AgentUnarchiveRequest(_)
        | Request::SendAgentMessageRequest(_)
        | Request::CreateAgentRequest(_)
        | Request::CancelAgentRequest(_)
        | Request::AgentBackgroundWorkStopRequest(_)
        | Request::AgentQueueWithdrawRequest(_)
        | Request::AgentQueuePromoteRequest(_)
        | Request::AgentConfigApplyRequest(_)
        | Request::AgentCreateRequest(_) => {
            Any(&[Permission::WorkspaceWrite, Permission::HubExecute])
        }
        Request::CloseItemsRequest(_)
        | Request::ProjectRenameRequest(_)
        | Request::ProjectIconSetRequest(_)
        | Request::ProjectRemoveRequest(_)
        | Request::WorkspaceMetadataUpdateRequest(_)
        | Request::WorkspacePinSetRequest(_)
        | Request::WorkspaceLabelAssignmentSetRequest(_)
        | Request::WorkspaceLabelUpdateRequest(_)
        | Request::WorkspaceLabelDeleteRequest(_)
        | Request::PaseoWorktreeArchiveRequest(_)
        | Request::CreatePaseoWorktreeRequest(_)
        | Request::OpenProjectRequest(_)
        | Request::ProjectAddRequest(_)
        | Request::ProjectCreateDirectoryRequest(_)
        | Request::ProjectGithubCloneRequest(_)
        | Request::WorkspaceCreateRequest(_) => Any(&[Permission::WorkspaceManage]),
        Request::WorkspaceTitleSetRequest(_)
        | Request::WorkspaceRecoveryRestoreRequest(_)
        | Request::WorkspaceArchiveUndoRequest(_)
        | Request::ArchiveWorkspaceRequest(_) => {
            Any(&[Permission::WorkspaceManage, Permission::HubExecute])
        }
        Request::DaemonTailscaleSetRequest(_)
        | Request::DaemonConfigReloadRequest(_)
        | Request::PluginCatalogGetRequest(_)
        | Request::PluginListRequest(_)
        | Request::PluginLogsGetRequest(_)
        | Request::PluginDirectoryInstallRequest(_)
        | Request::PluginDirectoryInspectRequest(_)
        | Request::PluginSourceInstallRequest(_)
        | Request::PluginSourceStatusRequest(_)
        | Request::PluginRegistryListRequest(_)
        | Request::PluginRegistryGetRequest(_)
        | Request::PluginSourceUpdateRequest(_)
        | Request::PluginSourceUpdatePreviewRequest(_)
        | Request::PluginSourceUpdateApplyRequest(_)
        | Request::PluginReloadRequest(_)
        | Request::PluginEnableRequest(_)
        | Request::PluginDisableRequest(_)
        | Request::PluginSetRequiredRequest(_)
        | Request::PluginRemoveRequest(_)
        | Request::PluginRpcInvokeRequest(_)
        | Request::PluginRpcSubscribeRequest(_)
        | Request::AgentSkillsReconcileRequest(_)
        | Request::AgentSkillsUninstallRequest(_)
        | Request::AgentSkillsSaveSelectionRequest(_)
        | Request::AgentSkillsImportLegacySelectionRequest(_)
        | Request::SetDaemonConfigRequest(_)
        | Request::ProviderInstallationUpdateRequest(_)
        | Request::ShutdownServerRequest(_)
        | Request::RestartServerRequest(_)
        | Request::DaemonUpdateRequest(_)
        | Request::SpeechLocalModelsDownloadRequest(_)
        | Request::SpeechLocalModelsDeleteRequest(_) => Any(&[Permission::DaemonManage]),
        Request::DaemonAuthPasswordSetRequest(_) => {
            All(&[Permission::DaemonManage, Permission::AccessManage])
        }
        Request::ProviderControlsListRequest(_)
        | Request::GetProvidersSnapshotRequest(_)
        | Request::RefreshProvidersSnapshotRequest(_) => {
            Any(&[Permission::DaemonRead, Permission::HubExecute])
        }
        Request::ScheduleCreate(_)
        | Request::ScheduleList(_)
        | Request::ScheduleInspect(_)
        | Request::ScheduleLogs(_)
        | Request::SchedulePause(_)
        | Request::ScheduleResume(_)
        | Request::ScheduleDelete(_)
        | Request::ScheduleRunOnce(_)
        | Request::ScheduleUpdate(_)
        | Request::LoopRun(_)
        | Request::LoopList(_)
        | Request::LoopInspect(_)
        | Request::LoopLogs(_)
        | Request::LoopStop(_) => Any(&[Permission::AutomationManage]),
    }
}

fn needed_to_hear(answer: &Answer) -> Need {
    match answer {
        // Older clients get the outcome of making an agent this way too.
        Answer::Status(status)
            if ["agent_created", "agent_create_failed"].contains(&&*status.payload.status) =>
        {
            Any(&[Permission::WorkspaceWrite, Permission::HubExecute])
        }
        Answer::Status(_) => Any(&[Permission::DaemonRead]),
        Answer::DaemonClientsListResponse(_)
        | Answer::DaemonClientsChanged(_)
        | Answer::McpServerAccessListResponse(_)
        | Answer::McpServerAccessChanged(_)
        | Answer::McpServerTokensCreateResponse(_)
        | Answer::McpServerCredentialsRevokeResponse(_)
        | Answer::McpServerApprovalsDecideResponse(_)
        | Answer::McpServerApprovalCodesCreateResponse(_)
        | Answer::DaemonGetPairingOfferResponse(_)
        | Answer::HubManagementDaemonPermissionsUpdateResponse(_) => {
            Any(&[Permission::AccessManage])
        }
        Answer::HostsListResponse(_)
        | Answer::HostsChanged(_)
        | Answer::AgentSkillsGetStatusResponse(_)
        | Answer::Pong(_)
        | Answer::DaemonGetStatusResponse(_)
        | Answer::DiagnosticsResponse(_)
        | Answer::GetDaemonConfigResponse(_)
        | Answer::ListProviderModelsResponse(_)
        | Answer::ListProviderModesResponse(_)
        | Answer::ListProviderFeaturesResponse(_)
        | Answer::ListAvailableProvidersResponse(_)
        | Answer::ProviderDiagnosticResponse(_)
        | Answer::ProviderInstallationInspectResponse(_)
        | Answer::ProviderInstallationCheckUpdatesResponse(_)
        | Answer::ProviderInstallationUpdateSubscribeResponse(_)
        | Answer::ProviderInstallationUpdateProgress(_)
        | Answer::ProviderInstallationUpdateCleared(_)
        | Answer::ProviderUsageListResponse(_)
        | Answer::UsageListReportsUpdate(_)
        | Answer::UsageListReportsResponse(_)
        | Answer::ListCommandsResponse(_)
        | Answer::SpeechLocalModelsListResponse(_) => Any(&[Permission::DaemonRead]),
        Answer::HostsAddResponse(_)
        | Answer::HostsUpdateResponse(_)
        | Answer::HostsRemoveResponse(_)
        | Answer::TunnelExposureOpenResponse(_)
        | Answer::TunnelExposureCloseResponse(_)
        | Answer::WorkspaceScriptTunnelOpenResponse(_)
        | Answer::WorkspaceScriptTunnelCloseResponse(_)
        | Answer::HubManagementDaemonConnectResponse(_)
        | Answer::HubManagementDaemonGetStatusResponse(_)
        | Answer::HubManagementDaemonDisconnectResponse(_) => Any(&[Permission::TunnelManage]),
        Answer::HostsLinkOpenResponse(_)
        | Answer::HostsRouteOpenResponse(_)
        | Answer::HostsRouteFrame(_)
        | Answer::HostsRouteClosed(_)
        | Answer::SubscriptionReleaseResponse(_)
        | Answer::RpcError(_) => Any(&[]),
        Answer::TunnelProvidersListResponse(_)
        | Answer::TunnelExposuresListResponse(_)
        | Answer::TunnelExposureChanged(_)
        | Answer::McpServerGetStatusResponse(_)
        | Answer::McpServerStatusChanged(_) => {
            Any(&[Permission::DaemonRead, Permission::TunnelManage])
        }
        Answer::McpServerConfigureResponse(_) => {
            Any(&[Permission::TunnelManage, Permission::AccessManage])
        }
        Answer::NetworkTunnelCreateTicketResponse(_)
        | Answer::BrowserHostRegisterResponse(_)
        | Answer::BrowserAutomationExecuteRequest(_)
        | Answer::AgentTimelineAppendResponse(_)
        | Answer::AudioOutput(_)
        | Answer::TranscriptionResult(_)
        | Answer::VoiceInputState(_)
        | Answer::DictationStreamAck(_)
        | Answer::DictationStreamFinishAccepted(_)
        | Answer::DictationStreamPartial(_)
        | Answer::DictationStreamFinal(_)
        | Answer::DictationStreamError(_)
        | Answer::WorkspaceSetupRunResponse(_)
        | Answer::StartWorkspaceScriptResponse(_)
        | Answer::WorkspaceScriptStartResponse(_)
        | Answer::WorkspaceScriptStopResponse(_)
        | Answer::AgentProviderSubagentsArchiveResponse(_)
        | Answer::ClearAgentAttentionResponse(_)
        | Answer::WorkspaceClearAttentionResponse(_)
        | Answer::WorkspaceMarkUnreadResponse(_)
        | Answer::AgentProviderSwitchResponse(_)
        | Answer::SetVoiceModeResponse(_)
        | Answer::WriteProjectConfigResponse(_)
        | Answer::SetAgentModeResponse(_)
        | Answer::SetAgentModelResponse(_)
        | Answer::SetAgentThinkingResponse(_)
        | Answer::SetAgentFeatureResponse(_)
        | Answer::AgentDetachResponse(_)
        | Answer::AgentRewindResponse(_)
        | Answer::UpdateAgentResponse(_)
        | Answer::AgentMetadataUpdateResponse(_)
        | Answer::WorkspaceBaseBranchSetResponse(_)
        | Answer::CheckoutCommitResponse(_)
        | Answer::CheckoutMergeResponse(_)
        | Answer::CheckoutMergeFromBaseResponse(_)
        | Answer::CheckoutPullResponse(_)
        | Answer::CheckoutPushResponse(_)
        | Answer::CheckoutDiscardChangesResponse(_)
        | Answer::CheckoutPrCreateResponse(_)
        | Answer::CheckoutPrMergeResponse(_)
        | Answer::CheckoutForgeSetAutoMergeResponse(_)
        | Answer::CheckoutGithubSetAutoMergeResponse(_)
        | Answer::CheckoutSwitchBranchResponse(_)
        | Answer::CheckoutRenameBranchResponse(_)
        | Answer::FsFileWriteResponse(_)
        | Answer::FsEntryCreateResponse(_)
        | Answer::FsEntryRenameResponse(_)
        | Answer::FsEntryDuplicateResponse(_)
        | Answer::FsEntryDeleteResponse(_)
        | Answer::FileUploadResponse(_)
        | Answer::CreateTerminalResponse(_)
        | Answer::TerminalRenameResponse(_)
        | Answer::KillTerminalResponse(_)
        | Answer::ChatCreateResponse(_)
        | Answer::ChatDeleteResponse(_)
        | Answer::ChatPostResponse(_) => Any(&[Permission::WorkspaceWrite]),
        Answer::SessionEventsSetSubscriptionResponse(_) => Any(&[
            Permission::WorkspaceRead,
            Permission::DaemonRead,
            Permission::HubExecute,
        ]),
        Answer::HubExecutionAgentCreateResponse(_)
        | Answer::HubExecutionAgentValidateResponse(_)
        | Answer::HubExecutionControlResponse(_)
        | Answer::HubExecutionAgentUpdate(_)
        | Answer::HubExecutionAgentStream(_) => Any(&[Permission::HubExecute]),
        Answer::PluginCatalogGetResponse(_)
        | Answer::PluginListResponse(_)
        | Answer::PluginLogsGetResponse(_)
        | Answer::PluginDirectoryInstallResponse(_)
        | Answer::PluginDirectoryInspectResponse(_)
        | Answer::PluginSourceInstallResponse(_)
        | Answer::PluginSourceStatusResponse(_)
        | Answer::PluginRegistryListResponse(_)
        | Answer::PluginRegistryGetResponse(_)
        | Answer::PluginSourceUpdateResponse(_)
        | Answer::PluginSourceUpdatePreviewResponse(_)
        | Answer::PluginSourceUpdateApplyResponse(_)
        | Answer::PluginReloadResponse(_)
        | Answer::PluginEnableResponse(_)
        | Answer::PluginDisableResponse(_)
        | Answer::PluginSetRequiredResponse(_)
        | Answer::PluginRemoveResponse(_)
        | Answer::PluginRpcInvokeResponse(_)
        | Answer::PluginRpcSubscribeResponse(_)
        | Answer::PluginRpcEvent(_)
        | Answer::PluginRpcClosed(_)
        | Answer::AgentSkillsReconcileResponse(_)
        | Answer::AgentSkillsUninstallResponse(_)
        | Answer::AgentSkillsSaveSelectionResponse(_)
        | Answer::AgentSkillsImportLegacySelectionResponse(_)
        | Answer::DaemonTailscaleSetResponse(_)
        | Answer::DaemonConfigReloadResponse(_)
        | Answer::SetDaemonConfigResponse(_)
        | Answer::ProviderInstallationUpdateResponse(_)
        | Answer::SpeechLocalModelsDownloadResponse(_)
        | Answer::SpeechLocalModelsDeleteResponse(_)
        | Answer::DaemonUpdateProgress(_)
        | Answer::DaemonUpdateResponse(_) => Any(&[Permission::DaemonManage]),
        Answer::ActivityLog(_)
        | Answer::AssistantChunk(_)
        | Answer::PushUnregisterResponse(_)
        | Answer::Artifact(_)
        | Answer::WorkspaceLabelListResponse(_)
        | Answer::WorkspaceLabelUpdate(_)
        | Answer::WorkspaceLabelDeleteInspectResponse(_)
        | Answer::ProjectUpdate(_)
        | Answer::ProjectSuggestionsResponse(_)
        | Answer::ScriptStatusUpdate(_)
        | Answer::WorkspaceSetupProgress(_)
        | Answer::WorkspaceSetupStatusResponse(_)
        | Answer::WorkspaceSetupSubscribeResponse(_)
        | Answer::FetchAgentHistoryResponse(_)
        | Answer::FetchRecentProviderSessionsResponse(_)
        | Answer::WorkspaceGithubSearchRepositoriesResponse(_)
        | Answer::WorkspaceScriptListResponse(_)
        | Answer::ListAvailableEditorsResponse(_)
        | Answer::OpenInEditorResponse(_)
        | Answer::AgentTimelineSearchResponse(_)
        | Answer::AgentTimelineListPromptsResponse(_)
        | Answer::AgentProviderSubagentsListResponse(_)
        | Answer::AgentProviderSubagentsTimelineGetResponse(_)
        | Answer::AgentProviderSubagentsUpdate(_)
        | Answer::AgentBackgroundWorkListResponse(_)
        | Answer::AgentBackgroundWorkUpdate(_)
        | Answer::AgentQueueSyncResponse(_)
        | Answer::AgentQueueUpdate(_)
        | Answer::AgentArchiveSyncResponse(_)
        | Answer::AgentArchiveUpdate(_)
        | Answer::AgentForkContextResponse(_)
        | Answer::CreationSubscribeResponse(_)
        | Answer::ReadProjectConfigResponse(_)
        | Answer::WaitForFinishResponse(_)
        | Answer::DiffSubscribeResponse(_)
        | Answer::CheckoutStatusResponse(_)
        | Answer::CheckoutStatusUpdate(_)
        | Answer::CheckoutDiffGetResponse(_)
        | Answer::SubscribeCheckoutDiffResponse(_)
        | Answer::CheckoutDiffUpdate(_)
        | Answer::CheckoutRefreshResponse(_)
        | Answer::CheckoutCommitsListResponse(_)
        | Answer::CheckoutWorktreesListResponse(_)
        | Answer::CheckoutCommitsFileDiffResponse(_)
        | Answer::CheckoutForgeGetCheckDetailsResponse(_)
        | Answer::CheckoutGithubGetCheckDetailsResponse(_)
        | Answer::CheckoutPrStatusResponse(_)
        | Answer::PullRequestTimelineResponse(_)
        | Answer::StashSaveResponse(_)
        | Answer::StashPopResponse(_)
        | Answer::StashListResponse(_)
        | Answer::ValidateBranchResponse(_)
        | Answer::BranchSuggestionsResponse(_)
        | Answer::ForgeSearchResponse(_)
        | Answer::GithubSearchResponse(_)
        | Answer::DirectorySuggestionsResponse(_)
        | Answer::PaseoWorktreeListResponse(_)
        | Answer::FileExplorerResponse(_)
        | Answer::FsFileSubscribeResponse(_)
        | Answer::FsFileUnsubscribeResponse(_)
        | Answer::FsFileUpdate(_)
        | Answer::ProjectIconResponse(_)
        | Answer::ProjectIconGetResponse(_)
        | Answer::FileDownloadTokenResponse(_)
        | Answer::ListTerminalsResponse(_)
        | Answer::TerminalsChanged(_)
        | Answer::SubscribeTerminalResponse(_)
        | Answer::CaptureTerminalResponse(_)
        | Answer::TerminalStreamExit(_)
        | Answer::TerminalAttentionRequired(_)
        | Answer::PluginNotification(_)
        | Answer::ChatListResponse(_)
        | Answer::ChatInspectResponse(_)
        | Answer::ChatReadResponse(_)
        | Answer::ChatWaitResponse(_) => Any(&[Permission::WorkspaceRead]),
        Answer::AgentUpdate(_)
        | Answer::WorkspaceUpdate(_)
        | Answer::ProjectListResponse(_)
        | Answer::AgentStream(_)
        | Answer::AgentStatus(_)
        | Answer::FetchAgentsResponse(_)
        | Answer::FetchWorkspacesResponse(_)
        | Answer::FetchWorkspaceResponse(_)
        | Answer::FetchAgentResponse(_)
        | Answer::FetchAgentTimelineResponse(_)
        | Answer::AgentTimelineReplacement(_)
        | Answer::AgentTimelineRewind(_)
        | Answer::WorkspaceArchiveSyncResponse(_)
        | Answer::WorkspaceArchiveUpdate(_)
        | Answer::AgentTimelineSetSubscriptionResponse(_)
        | Answer::AgentAttentionRequired(_)
        | Answer::WorkspaceRecoveryInspectResponse(_)
        | Answer::WorkspaceArchiveListResponse(_)
        | Answer::WorkspaceArchiveInspectResponse(_)
        | Answer::AgentPermissionRequest(_)
        | Answer::AgentDeleted(_)
        | Answer::AgentArchived(_)
        | Answer::AgentUnarchiveResponse(_) => {
            Any(&[Permission::WorkspaceRead, Permission::HubExecute])
        }
        Answer::WorkspaceLabelAssignmentSetResponse(_)
        | Answer::WorkspaceLabelUpdateResponse(_)
        | Answer::WorkspaceLabelDeleteResponse(_)
        | Answer::ProjectAddResponse(_)
        | Answer::ProjectCreateDirectoryResponse(_)
        | Answer::OpenProjectResponse(_)
        | Answer::ProjectGithubCloneResponse(_)
        | Answer::WorkspaceCreateResponse(_)
        | Answer::WorkspaceCreateUpdate(_)
        | Answer::ProjectRenameResponse(_)
        | Answer::ProjectIconSetResponse(_)
        | Answer::ProjectRemoveResponse(_)
        | Answer::WorkspaceMetadataUpdateResponse(_)
        | Answer::WorkspacePinSetResponse(_)
        | Answer::CloseItemsResponse(_)
        | Answer::PaseoWorktreeArchiveResponse(_)
        | Answer::CreatePaseoWorktreeResponse(_) => Any(&[Permission::WorkspaceManage]),
        Answer::ArchiveWorkspaceResponse(_)
        | Answer::WorkspaceTitleSetResponse(_)
        | Answer::WorkspaceRecoveryRestoreResponse(_)
        | Answer::WorkspaceArchiveUndoResponse(_) => {
            Any(&[Permission::WorkspaceManage, Permission::HubExecute])
        }
        Answer::AgentBackgroundWorkStopResponse(_)
        | Answer::AgentQueueWithdrawResponse(_)
        | Answer::AgentQueuePromoteResponse(_)
        | Answer::CancelAgentResponse(_)
        | Answer::AgentCreateResponse(_)
        | Answer::AgentCreateUpdate(_)
        | Answer::SendAgentMessageResponse(_)
        | Answer::AgentConfigApplyResponse(_)
        | Answer::AgentPermissionResolved(_) => {
            Any(&[Permission::WorkspaceWrite, Permission::HubExecute])
        }
        Answer::DaemonAuthPasswordSetResponse(_) => {
            All(&[Permission::DaemonManage, Permission::AccessManage])
        }
        Answer::ProviderControlsListResponse(_)
        | Answer::GetProvidersSnapshotResponse(_)
        | Answer::ProvidersSnapshotUpdate(_)
        | Answer::RefreshProvidersSnapshotResponse(_) => {
            Any(&[Permission::DaemonRead, Permission::HubExecute])
        }
        Answer::ScheduleCreateResponse(_)
        | Answer::ScheduleListResponse(_)
        | Answer::ScheduleInspectResponse(_)
        | Answer::ScheduleLogsResponse(_)
        | Answer::SchedulePauseResponse(_)
        | Answer::ScheduleResumeResponse(_)
        | Answer::ScheduleDeleteResponse(_)
        | Answer::ScheduleRunOnceResponse(_)
        | Answer::ScheduleUpdateResponse(_)
        | Answer::LoopRunResponse(_)
        | Answer::LoopListResponse(_)
        | Answer::LoopInspectResponse(_)
        | Answer::LoopLogsResponse(_)
        | Answer::LoopStopResponse(_) => Any(&[Permission::AutomationManage]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn request(value: Value) -> Request {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_client_that_only_looks_changes_nothing() {
        let viewer =
            Rights::owner().limited_to(&[Permission::WorkspaceRead, Permission::DaemonRead]);
        assert_eq!(
            viewer.list(),
            [Permission::DaemonRead, Permission::WorkspaceRead]
        );
        let nobody = Rights::owner().limited_to(&[]);
        let release = json!({ "type": "subscription.release.request", "requestId": "r", "subscriptionId": "s" });
        for (message, viewer_may, nobody_may) in [
            (
                json!({ "type": "fetch_agents_request", "requestId": "r" }),
                true,
                false,
            ),
            (
                json!({ "type": "daemon.clients.list.request", "requestId": "r" }),
                false,
                false,
            ),
            (
                json!({ "type": "delete_agent_request", "requestId": "r", "agentId": "a" }),
                false,
                false,
            ),
            (release, true, true),
        ] {
            let request = request(message);
            assert!(Rights::owner().allow_request(&request));
            assert_eq!(viewer.allow_request(&request), viewer_may, "{request:?}");
            assert_eq!(nobody.allow_request(&request), nobody_may, "{request:?}");
        }
        assert!(!viewer.reach_daemon_files() && Rights::owner().reach_daemon_files());
    }

    #[test]
    fn the_outcome_of_a_new_agent_needs_the_right_to_make_one() {
        let status = |status: &str| -> Answer {
            serde_json::from_value(json!({ "type": "status", "payload": { "status": status } }))
                .unwrap()
        };
        let viewer = Rights::owner().limited_to(&[Permission::DaemonRead]);
        assert!(viewer.allow_answer(&status("restart_requested")));
        assert!(!viewer.allow_answer(&status("agent_created")));
        let worker = Rights::owner().limited_to(&[Permission::WorkspaceWrite]);
        assert!(!worker.allow_answer(&status("restart_requested")));
        assert!(worker.allow_answer(&status("agent_created")));
    }
}
