//! Which message answers which request.

#[allow(clippy::wildcard_imports, reason = "nearly every message")]
use paseo_protocol::*;

use super::{Ask, Duration, RequestId};

pairs! {
    DaemonClientsListRequest(DaemonClientsListRequest) = "daemon.clients.list.request"
        => DaemonClientsListResponse(DaemonClientsListResponse) = "daemon.clients.list.response",
    HostsListRequest(HostsListRequest) = "hosts.list.request"
        => HostsListResponse(HostsListResponse) = "hosts.list.response",
    HostsAddRequest(HostsAddRequest) = "hosts.add.request"
        => HostsAddResponse(HostsAddResponse) = "hosts.add.response",
    HostsUpdateRequest(HostsUpdateRequest) = "hosts.update.request"
        => HostsUpdateResponse(HostsUpdateResponse) = "hosts.update.response",
    HostsRemoveRequest(HostsRemoveRequest) = "hosts.remove.request"
        => HostsRemoveResponse(HostsRemoveResponse) = "hosts.remove.response",
    HostsLinkOpenRequest(HostsLinkOpenRequest) = "hosts.link.open.request"
        => HostsLinkOpenResponse(HostsLinkOpenResponse) = "hosts.link.open.response",
    HostsRouteOpenRequest(HostsRouteOpenRequest) = "hosts.route.open.request"
        => HostsRouteOpenResponse(HostsRouteOpenResponse) = "hosts.route.open.response",
    TunnelProvidersListRequest(TunnelProvidersListRequest) = "tunnel.providers.list.request"
        => TunnelProvidersListResponse(TunnelProvidersListResponse) = "tunnel.providers.list.response",
    TunnelExposuresListRequest(TunnelExposuresListRequest) = "tunnel.exposures.list.request"
        => TunnelExposuresListResponse(TunnelExposuresListResponse) = "tunnel.exposures.list.response",
    TunnelExposureOpenRequest(TunnelExposureOpenRequest) = "tunnel.exposure.open.request"
        => TunnelExposureOpenResponse(TunnelExposureOpenResponse) = "tunnel.exposure.open.response",
    TunnelExposureCloseRequest(TunnelExposureCloseRequest) = "tunnel.exposure.close.request"
        => TunnelExposureCloseResponse(TunnelExposureCloseResponse) = "tunnel.exposure.close.response",
    McpServerGetStatusRequest(McpServerGetStatusRequest) = "mcp_server.get_status.request"
        => McpServerGetStatusResponse(McpServerGetStatusResponse) = "mcp_server.get_status.response",
    McpServerConfigureRequest(McpServerConfigureRequest) = "mcp_server.configure.request"
        => McpServerConfigureResponse(McpServerConfigureResponse) = "mcp_server.configure.response",
    McpServerAccessListRequest(McpServerAccessListRequest) = "mcp_server.access.list.request"
        => McpServerAccessListResponse(McpServerAccessListResponse) = "mcp_server.access.list.response",
    McpServerTokensCreateRequest(McpServerTokensCreateRequest) = "mcp_server.tokens.create.request"
        => McpServerTokensCreateResponse(McpServerTokensCreateResponse) = "mcp_server.tokens.create.response",
    McpServerCredentialsRevokeRequest(McpServerCredentialsRevokeRequest) = "mcp_server.credentials.revoke.request"
        => McpServerCredentialsRevokeResponse(McpServerCredentialsRevokeResponse) = "mcp_server.credentials.revoke.response",
    McpServerApprovalsDecideRequest(McpServerApprovalsDecideRequest) = "mcp_server.approvals.decide.request"
        => McpServerApprovalsDecideResponse(McpServerApprovalsDecideResponse) = "mcp_server.approvals.decide.response",
    McpServerApprovalCodesCreateRequest(McpServerApprovalCodesCreateRequest) = "mcp_server.approval_codes.create.request"
        => McpServerApprovalCodesCreateResponse(McpServerApprovalCodesCreateResponse) = "mcp_server.approval_codes.create.response",
    NetworkTunnelCreateTicketRequest(NetworkTunnelCreateTicketRequest) = "network.tunnel.create_ticket.request"
        => NetworkTunnelCreateTicketResponse(NetworkTunnelCreateTicketResponse) = "network.tunnel.create_ticket.response",
    BrowserHostRegisterRequest(BrowserHostRegisterRequest) = "browser.host.register.request"
        => BrowserHostRegisterResponse(BrowserHostRegisterResponse) = "browser.host.register.response",
    SubscriptionReleaseRequest(SubscriptionReleaseRequest) = "subscription.release.request"
        => SubscriptionReleaseResponse(SubscriptionReleaseResponse) = "subscription.release.response",
    SessionEventsSetSubscriptionRequest(SessionEventsSetSubscriptionRequest) = "session.events.set_subscription.request"
        => SessionEventsSetSubscriptionResponse(SessionEventsSetSubscriptionResponse) = "session.events.set_subscription.response",
    HubExecutionAgentCreateRequest(HubExecutionAgentCreateRequest) = "hub.execution.agent.create.request"
        => HubExecutionAgentCreateResponse(HubExecutionAgentCreateResponse) = "hub.execution.agent.create.response",
    HubExecutionAgentValidateRequest(HubExecutionAgentValidateRequest) = "hub.execution.agent.validate.request"
        => HubExecutionAgentValidateResponse(HubExecutionAgentValidateResponse) = "hub.execution.agent.validate.response",
    HubExecutionControlRequest(HubExecutionControlRequest) = "hub.execution.control.request"
        => HubExecutionControlResponse(HubExecutionControlResponse) = "hub.execution.control.response",
    FetchAgentsRequest(FetchAgentsRequestMessage) = "fetch_agents_request"
        => FetchAgentsResponse(FetchAgentsResponseMessage) = "fetch_agents_response",
    FetchAgentHistoryRequest(FetchAgentHistoryRequestMessage) = "fetch_agent_history_request"
        => FetchAgentHistoryResponse(FetchAgentHistoryResponseMessage) = "fetch_agent_history_response",
    FetchRecentProviderSessionsRequest(FetchRecentProviderSessionsRequestMessage) = "fetch_recent_provider_sessions_request"
        => FetchRecentProviderSessionsResponse(FetchRecentProviderSessionsResponseMessage) = "fetch_recent_provider_sessions_response" within 100,
    FetchWorkspacesRequest(FetchWorkspacesRequestMessage) = "fetch_workspaces_request"
        => FetchWorkspacesResponse(FetchWorkspacesResponseMessage) = "fetch_workspaces_response",
    FetchWorkspaceRequest(FetchWorkspaceRequestMessage) = "fetch_workspace_request"
        => FetchWorkspaceResponse(FetchWorkspaceResponseMessage) = "fetch_workspace_response",
    ProjectListRequest(ProjectListRequestMessage) = "project.list.request"
        => ProjectListResponse(ProjectListResponseMessage) = "project.list.response",
    ProjectSuggestionsRequest(ProjectSuggestionsRequest) = "project.suggestions.request"
        => ProjectSuggestionsResponse(ProjectSuggestionsResponse) = "project.suggestions.response" within 120,
    FetchAgentRequest(FetchAgentRequestMessage) = "fetch_agent_request"
        => FetchAgentResponse(FetchAgentResponseMessage) = "fetch_agent_response",
    ArchiveAgentRequest(ArchiveAgentRequestMessage) = "archive_agent_request"
        => AgentArchived(AgentArchivedMessage) = "agent_archived",
    RefreshAgentRequest(RefreshAgentRequestMessage) = "refresh_agent_request"
        => Status(StatusMessage) = "status",
    AgentUnarchiveRequest(AgentUnarchiveRequestMessage) = "agent.unarchive.request"
        => AgentUnarchiveResponse(AgentUnarchiveResponseMessage) = "agent.unarchive.response",
    CloseItemsRequest(CloseItemsRequestMessage) = "close_items_request"
        => CloseItemsResponse(CloseItemsResponse) = "close_items_response",
    UpdateAgentRequest(UpdateAgentRequestMessage) = "update_agent_request"
        => UpdateAgentResponse(UpdateAgentResponseMessage) = "update_agent_response",
    ProjectRenameRequest(ProjectRenameRequest) = "project.rename.request"
        => ProjectRenameResponse(ProjectRenameResponse) = "project.rename.response",
    ProjectIconSetRequest(ProjectIconSetRequest) = "project.icon.set.request"
        => ProjectIconSetResponse(ProjectIconSetResponse) = "project.icon.set.response",
    ProjectRemoveRequest(ProjectRemoveRequest) = "project.remove.request"
        => ProjectRemoveResponse(ProjectRemoveResponse) = "project.remove.response" as_long_as it_takes,
    WorkspaceTitleSetRequest(WorkspaceTitleSetRequest) = "workspace.title.set.request"
        => WorkspaceTitleSetResponse(WorkspaceTitleSetResponse) = "workspace.title.set.response",
    AgentMetadataUpdateRequest(AgentMetadataUpdateRequest) = "agent.metadata.update.request"
        => AgentMetadataUpdateResponse(AgentMetadataUpdateResponse) = "agent.metadata.update.response",
    WorkspaceMetadataUpdateRequest(WorkspaceMetadataUpdateRequest) = "workspace.metadata.update.request"
        => WorkspaceMetadataUpdateResponse(WorkspaceMetadataUpdateResponse) = "workspace.metadata.update.response",
    WorkspacePinSetRequest(WorkspacePinSetRequest) = "workspace.pin.set.request"
        => WorkspacePinSetResponse(WorkspacePinSetResponse) = "workspace.pin.set.response",
    WorkspaceBaseBranchSetRequest(WorkspaceBaseBranchSetRequest) = "workspace.base_branch.set.request"
        => WorkspaceBaseBranchSetResponse(WorkspaceBaseBranchSetResponse) = "workspace.base_branch.set.response",
    WorkspaceLabelListRequest(WorkspaceLabelListRequest) = "workspace.label.list.request"
        => WorkspaceLabelListResponse(WorkspaceLabelListResponse) = "workspace.label.list.response",
    WorkspaceLabelAssignmentSetRequest(WorkspaceLabelAssignmentSetRequest) = "workspace.label.assignment.set.request"
        => WorkspaceLabelAssignmentSetResponse(WorkspaceLabelAssignmentSetResponse) = "workspace.label.assignment.set.response",
    WorkspaceLabelUpdateRequest(WorkspaceLabelUpdateRequest) = "workspace.label.update.request"
        => WorkspaceLabelUpdateResponse(WorkspaceLabelUpdateResponse) = "workspace.label.update.response",
    WorkspaceLabelDeleteRequest(WorkspaceLabelDeleteRequest) = "workspace.label.delete.request"
        => WorkspaceLabelDeleteResponse(WorkspaceLabelDeleteResponse) = "workspace.label.delete.response",
    WorkspaceLabelDeleteInspectRequest(WorkspaceLabelDeleteInspectRequest) = "workspace.label.delete.inspect.request"
        => WorkspaceLabelDeleteInspectResponse(WorkspaceLabelDeleteInspectResponse) = "workspace.label.delete.inspect.response",
    WorkspaceRecoveryInspectRequest(WorkspaceRecoveryInspectRequest) = "workspace.recovery.inspect.request"
        => WorkspaceRecoveryInspectResponse(WorkspaceRecoveryInspectResponse) = "workspace.recovery.inspect.response",
    WorkspaceRecoveryRestoreRequest(WorkspaceRecoveryRestoreRequest) = "workspace.recovery.restore.request"
        => WorkspaceRecoveryRestoreResponse(WorkspaceRecoveryRestoreResponse) = "workspace.recovery.restore.response" as_long_as it_takes,
    WorkspaceArchiveListRequest(WorkspaceArchiveListRequest) = "workspace.archive.list.request"
        => WorkspaceArchiveListResponse(WorkspaceArchiveListResponse) = "workspace.archive.list.response",
    WorkspaceArchiveUndoRequest(WorkspaceArchiveUndoRequest) = "workspace.archive.undo.request"
        => WorkspaceArchiveUndoResponse(WorkspaceArchiveUndoResponse) = "workspace.archive.undo.response" as_long_as it_takes,
    WorkspaceArchiveInspectRequest(WorkspaceArchiveInspectRequest) = "workspace.archive.inspect.request"
        => WorkspaceArchiveInspectResponse(WorkspaceArchiveInspectResponse) = "workspace.archive.inspect.response",
    SendAgentMessageRequest(SendAgentMessageRequest) = "send_agent_message_request"
        => SendAgentMessageResponse(SendAgentMessageResponseMessage) = "send_agent_message_response" within 150,
    ClearAgentAttention(ClearAgentAttentionMessage) = "clear_agent_attention"
        => ClearAgentAttentionResponse(ClearAgentAttentionResponseMessage) = "clear_agent_attention_response",
    CancelAgentRequest(CancelAgentRequestMessage) = "cancel_agent_request"
        => CancelAgentResponse(CancelAgentResponseMessage) = "cancel_agent_response",
    AgentProviderSwitchRequest(AgentProviderSwitchRequest) = "agent.provider.switch.request"
        => AgentProviderSwitchResponse(AgentProviderSwitchResponseMessage) = "agent.provider.switch.response",
    WaitForFinishRequest(WaitForFinishRequest) = "wait_for_finish_request"
        => WaitForFinishResponse(WaitForFinishResponseMessage) = "wait_for_finish_response" as_long_as it_takes,
    DaemonGetStatusRequest(DaemonGetStatusRequest) = "daemon.get_status.request"
        => DaemonGetStatusResponse(DaemonGetStatusResponse) = "daemon.get_status.response",
    DaemonTailscaleSetRequest(DaemonTailscaleSetRequest) = "daemon.tailscale.set.request"
        => DaemonTailscaleSetResponse(DaemonTailscaleSetResponse) = "daemon.tailscale.set.response",
    DaemonGetPairingOfferRequest(DaemonGetPairingOfferRequest) = "daemon.get_pairing_offer.request"
        => DaemonGetPairingOfferResponse(DaemonGetPairingOfferResponse) = "daemon.get_pairing_offer.response",
    DaemonConfigReloadRequest(DaemonConfigReloadRequest) = "daemon.config.reload.request"
        => DaemonConfigReloadResponse(DaemonConfigReloadResponse) = "daemon.config.reload.response",
    DaemonAuthPasswordSetRequest(DaemonAuthPasswordSetRequest) = "daemon.auth.password.set.request"
        => DaemonAuthPasswordSetResponse(DaemonAuthPasswordSetResponse) = "daemon.auth.password.set.response",
    HubManagementDaemonConnectRequest(HubManagementDaemonConnectRequest) = "hub.management.daemon.connect.request"
        => HubManagementDaemonConnectResponse(HubManagementDaemonConnectResponse) = "hub.management.daemon.connect.response",
    HubManagementDaemonGetStatusRequest(HubManagementDaemonGetStatusRequest) = "hub.management.daemon.get_status.request"
        => HubManagementDaemonGetStatusResponse(HubManagementDaemonGetStatusResponse) = "hub.management.daemon.get_status.response",
    HubManagementDaemonDisconnectRequest(HubManagementDaemonDisconnectRequest) = "hub.management.daemon.disconnect.request"
        => HubManagementDaemonDisconnectResponse(HubManagementDaemonDisconnectResponse) = "hub.management.daemon.disconnect.response",
    HubManagementDaemonPermissionsUpdateRequest(HubManagementDaemonPermissionsUpdateRequest) = "hub.management.daemon.permissions.update.request"
        => HubManagementDaemonPermissionsUpdateResponse(HubManagementDaemonPermissionsUpdateResponse) = "hub.management.daemon.permissions.update.response",
    DiagnosticsRequest(DiagnosticsRequest) = "diagnostics.request"
        => DiagnosticsResponse(DiagnosticsResponse) = "diagnostics.response",
    PluginCatalogGetRequest(PluginCatalogGetRequest) = "plugin.catalog.get.request"
        => PluginCatalogGetResponse(PluginCatalogGetResponse) = "plugin.catalog.get.response",
    PluginListRequest(PluginListRequest) = "plugin.list.request"
        => PluginListResponse(PluginListResponse) = "plugin.list.response",
    PluginLogsGetRequest(PluginLogsGetRequest) = "plugin.logs.get.request"
        => PluginLogsGetResponse(PluginLogsGetResponse) = "plugin.logs.get.response",
    PluginDirectoryInstallRequest(PluginDirectoryInstallRequest) = "plugin.directory.install.request"
        => PluginDirectoryInstallResponse(PluginDirectoryInstallResponse) = "plugin.directory.install.response",
    PluginDirectoryInspectRequest(PluginDirectoryInspectRequest) = "plugin.directory.inspect.request"
        => PluginDirectoryInspectResponse(PluginDirectoryInspectResponse) = "plugin.directory.inspect.response",
    PluginSourceInstallRequest(PluginSourceInstallRequest) = "plugin.source.install.request"
        => PluginSourceInstallResponse(PluginSourceInstallResponse) = "plugin.source.install.response" within 300,
    PluginSourceStatusRequest(PluginSourceStatusRequest) = "plugin.source.status.request"
        => PluginSourceStatusResponse(PluginSourceStatusResponse) = "plugin.source.status.response",
    PluginRegistryListRequest(PluginRegistryListRequest) = "plugin.registry.list.request"
        => PluginRegistryListResponse(PluginRegistryListResponse) = "plugin.registry.list.response",
    PluginRegistryGetRequest(PluginRegistryGetRequest) = "plugin.registry.get.request"
        => PluginRegistryGetResponse(PluginRegistryGetResponse) = "plugin.registry.get.response",
    PluginSourceUpdateRequest(PluginSourceUpdateRequest) = "plugin.source.update.request"
        => PluginSourceUpdateResponse(PluginSourceUpdateResponse) = "plugin.source.update.response",
    PluginSourceUpdatePreviewRequest(PluginUpdatePreviewRequest) = "plugin.source.update.preview.request"
        => PluginSourceUpdatePreviewResponse(PluginUpdatePreviewResponse) = "plugin.source.update.preview.response" within 300,
    PluginSourceUpdateApplyRequest(PluginUpdateApplyRequest) = "plugin.source.update.apply.request"
        => PluginSourceUpdateApplyResponse(PluginUpdateApplyResponse) = "plugin.source.update.apply.response" within 300,
    PluginReloadRequest(PluginReloadRequest) = "plugin.reload.request"
        => PluginReloadResponse(PluginReloadResponse) = "plugin.reload.response" as_long_as it_takes,
    PluginEnableRequest(PluginEnableRequest) = "plugin.enable.request"
        => PluginEnableResponse(PluginEnableResponse) = "plugin.enable.response",
    PluginDisableRequest(PluginDisableRequest) = "plugin.disable.request"
        => PluginDisableResponse(PluginDisableResponse) = "plugin.disable.response",
    PluginSetRequiredRequest(PluginSetRequiredRequest) = "plugin.set_required.request"
        => PluginSetRequiredResponse(PluginSetRequiredResponse) = "plugin.set_required.response",
    PluginRemoveRequest(PluginRemoveRequest) = "plugin.remove.request"
        => PluginRemoveResponse(PluginRemoveResponse) = "plugin.remove.response",
    PluginRpcInvokeRequest(PluginRpcInvokeRequest) = "plugin.rpc.invoke.request"
        => PluginRpcInvokeResponse(PluginRpcInvokeResponse) = "plugin.rpc.invoke.response",
    PluginRpcSubscribeRequest(PluginRpcSubscribeRequest) = "plugin.rpc.subscribe.request"
        => PluginRpcSubscribeResponse(PluginRpcSubscribeResponse) = "plugin.rpc.subscribe.response",
    AgentTimelineAppendRequest(AgentTimelineAppendRequest) = "agent.timeline.append.request"
        => AgentTimelineAppendResponse(AgentTimelineAppendResponse) = "agent.timeline.append.response",
    AgentSkillsGetStatusRequest(AgentSkillsGetStatusRequest) = "agent.skills.get_status.request"
        => AgentSkillsGetStatusResponse(AgentSkillsGetStatusResponse) = "agent.skills.get_status.response",
    AgentSkillsReconcileRequest(AgentSkillsReconcileRequest) = "agent.skills.reconcile.request"
        => AgentSkillsReconcileResponse(AgentSkillsReconcileResponse) = "agent.skills.reconcile.response",
    AgentSkillsUninstallRequest(AgentSkillsUninstallRequest) = "agent.skills.uninstall.request"
        => AgentSkillsUninstallResponse(AgentSkillsUninstallResponse) = "agent.skills.uninstall.response",
    AgentSkillsSaveSelectionRequest(AgentSkillsSaveSelectionRequest) = "agent.skills.save_selection.request"
        => AgentSkillsSaveSelectionResponse(AgentSkillsSaveSelectionResponse) = "agent.skills.save_selection.response",
    AgentSkillsImportLegacySelectionRequest(AgentSkillsImportLegacySelectionRequest) = "agent.skills.import_legacy_selection.request"
        => AgentSkillsImportLegacySelectionResponse(AgentSkillsImportLegacySelectionResponse) = "agent.skills.import_legacy_selection.response",
    GetDaemonConfigRequest(GetDaemonConfigRequestMessage) = "get_daemon_config_request"
        => GetDaemonConfigResponse(GetDaemonConfigResponseMessage) = "get_daemon_config_response",
    SetDaemonConfigRequest(SetDaemonConfigRequestMessage) = "set_daemon_config_request"
        => SetDaemonConfigResponse(SetDaemonConfigResponseMessage) = "set_daemon_config_response",
    ReadProjectConfigRequest(ReadProjectConfigRequestMessage) = "read_project_config_request"
        => ReadProjectConfigResponse(ReadProjectConfigResponseMessage) = "read_project_config_response",
    WriteProjectConfigRequest(WriteProjectConfigRequestMessage) = "write_project_config_request"
        => WriteProjectConfigResponse(WriteProjectConfigResponseMessage) = "write_project_config_response",
    ListProviderModelsRequest(ListProviderModelsRequestMessage) = "list_provider_models_request"
        => ListProviderModelsResponse(ListProviderModelsResponseMessage) = "list_provider_models_response" within 90,
    ListProviderModesRequest(ListProviderModesRequestMessage) = "list_provider_modes_request"
        => ListProviderModesResponse(ListProviderModesResponseMessage) = "list_provider_modes_response" within 90,
    ListProviderFeaturesRequest(ListProviderFeaturesRequestMessage) = "list_provider_features_request"
        => ListProviderFeaturesResponse(ListProviderFeaturesResponseMessage) = "list_provider_features_response" within 90,
    ProviderControlsListRequest(ProviderControlsListRequestMessage) = "provider.controls.list.request"
        => ProviderControlsListResponse(ProviderControlsListResponseMessage) = "provider.controls.list.response" within 90,
    ListAvailableProvidersRequest(ListAvailableProvidersRequestMessage) = "list_available_providers_request"
        => ListAvailableProvidersResponse(ListAvailableProvidersResponse) = "list_available_providers_response",
    GetProvidersSnapshotRequest(GetProvidersSnapshotRequestMessage) = "get_providers_snapshot_request"
        => GetProvidersSnapshotResponse(GetProvidersSnapshotResponseMessage) = "get_providers_snapshot_response",
    RefreshProvidersSnapshotRequest(RefreshProvidersSnapshotRequestMessage) = "refresh_providers_snapshot_request"
        => RefreshProvidersSnapshotResponse(RefreshProvidersSnapshotResponseMessage) = "refresh_providers_snapshot_response" within 120,
    ProviderDiagnosticRequest(ProviderDiagnosticRequestMessage) = "provider_diagnostic_request"
        => ProviderDiagnosticResponse(ProviderDiagnosticResponseMessage) = "provider_diagnostic_response" within 180,
    ProviderInstallationInspectRequest(ProviderInstallationInspectRequestMessage) = "provider.installation.inspect.request"
        => ProviderInstallationInspectResponse(ProviderInstallationInspectResponseMessage) = "provider.installation.inspect.response",
    ProviderInstallationCheckUpdatesRequest(ProviderInstallationCheckUpdatesRequestMessage) = "provider.installation.check_updates.request"
        => ProviderInstallationCheckUpdatesResponse(ProviderInstallationCheckUpdatesResponseMessage) = "provider.installation.check_updates.response",
    ProviderInstallationUpdateRequest(ProviderInstallationUpdateRequestMessage) = "provider.installation.update.request"
        => ProviderInstallationUpdateResponse(ProviderInstallationUpdateResponseMessage) = "provider.installation.update.response",
    ProviderInstallationUpdateSubscribeRequest(ProviderInstallationUpdateSubscribeRequestMessage) = "provider.installation.update.subscribe.request"
        => ProviderInstallationUpdateSubscribeResponse(ProviderInstallationUpdateSubscribeResponseMessage) = "provider.installation.update.subscribe.response",
    ProviderUsageListRequest(ProviderUsageListRequestMessage) = "provider.usage.list.request"
        => ProviderUsageListResponse(ProviderUsageListResponseMessage) = "provider.usage.list.response",
    UsageListReportsRequest(UsageListReportsRequestMessage) = "usage.list_reports.request"
        => UsageListReportsResponse(UsageListReportsResponseMessage) = "usage.list_reports.response",
    RestartServerRequest(RestartServerRequestMessage) = "restart_server_request"
        => Status(StatusMessage) = "status",
    DaemonUpdateRequest(DaemonUpdateRequestMessage) = "daemon.update.request"
        => DaemonUpdateResponse(DaemonUpdateResponse) = "daemon.update.response" within 300,
    FetchAgentTimelineRequest(FetchAgentTimelineRequestMessage) = "fetch_agent_timeline_request"
        => FetchAgentTimelineResponse(FetchAgentTimelineResponseMessage) = "fetch_agent_timeline_response",
    AgentTimelineSearchRequest(AgentTimelineSearchRequestMessage) = "agent.timeline.search.request"
        => AgentTimelineSearchResponse(AgentTimelineSearchResponseMessage) = "agent.timeline.search.response",
    AgentTimelineListPromptsRequest(AgentTimelineListPromptsRequestMessage) = "agent.timeline.list_prompts.request"
        => AgentTimelineListPromptsResponse(AgentTimelineListPromptsResponseMessage) = "agent.timeline.list_prompts.response",
    AgentProviderSubagentsListRequest(ProviderSubagentListRequestMessage) = "agent.provider_subagents.list.request"
        => AgentProviderSubagentsListResponse(ProviderSubagentListResponseMessage) = "agent.provider_subagents.list.response",
    AgentProviderSubagentsArchiveRequest(ProviderSubagentsArchiveRequestMessage) = "agent.provider_subagents.archive.request"
        => AgentProviderSubagentsArchiveResponse(ProviderSubagentsArchiveResponseMessage) = "agent.provider_subagents.archive.response",
    AgentBackgroundWorkListRequest(AgentBackgroundWorkListRequestMessage) = "agent.background_work.list.request"
        => AgentBackgroundWorkListResponse(AgentBackgroundWorkListResponseMessage) = "agent.background_work.list.response",
    AgentBackgroundWorkStopRequest(AgentBackgroundWorkStopRequestMessage) = "agent.background_work.stop.request"
        => AgentBackgroundWorkStopResponse(AgentBackgroundWorkStopResponseMessage) = "agent.background_work.stop.response" within 30,
    AgentQueueSyncRequest(AgentQueueSyncRequestMessage) = "agent.queue.sync.request"
        => AgentQueueSyncResponse(AgentQueueSyncResponseMessage) = "agent.queue.sync.response",
    WorkspaceArchiveSyncRequest(ArchivedWorkspaceHeadSyncRequestMessage) = "workspace.archive.sync.request"
        => WorkspaceArchiveSyncResponse(ArchivedWorkspaceHeadSyncResponseMessage) = "workspace.archive.sync.response",
    AgentArchiveSyncRequest(ArchivedAgentHeadSyncRequestMessage) = "agent.archive.sync.request"
        => AgentArchiveSyncResponse(ArchivedAgentHeadSyncResponseMessage) = "agent.archive.sync.response",
    AgentQueueWithdrawRequest(AgentQueueWithdrawRequestMessage) = "agent.queue.withdraw.request"
        => AgentQueueWithdrawResponse(AgentQueueWithdrawResponseMessage) = "agent.queue.withdraw.response",
    AgentQueuePromoteRequest(AgentQueuePromoteRequestMessage) = "agent.queue.promote.request"
        => AgentQueuePromoteResponse(AgentQueuePromoteResponseMessage) = "agent.queue.promote.response" within 150,
    AgentProviderSubagentsTimelineGetRequest(ProviderSubagentTimelineRequestMessage) = "agent.provider_subagents.timeline.get.request"
        => AgentProviderSubagentsTimelineGetResponse(ProviderSubagentTimelineResponseMessage) = "agent.provider_subagents.timeline.get.response",
    AgentTimelineSetSubscriptionRequest(SetAgentTimelineSubscriptionRequestMessage) = "agent.timeline.set_subscription.request"
        => AgentTimelineSetSubscriptionResponse(SetAgentTimelineSubscriptionResponseMessage) = "agent.timeline.set_subscription.response",
    AgentForkContextRequest(AgentForkContextRequestMessage) = "agent.fork_context.request"
        => AgentForkContextResponse(AgentForkContextResponseMessage) = "agent.fork_context.response" within 15,
    SetAgentModeRequest(SetAgentModeRequestMessage) = "set_agent_mode_request"
        => SetAgentModeResponse(SetAgentModeResponseMessage) = "set_agent_mode_response",
    SetAgentModelRequest(SetAgentModelRequestMessage) = "set_agent_model_request"
        => SetAgentModelResponse(SetAgentModelResponseMessage) = "set_agent_model_response",
    SetAgentThinkingRequest(SetAgentThinkingRequestMessage) = "set_agent_thinking_request"
        => SetAgentThinkingResponse(SetAgentThinkingResponseMessage) = "set_agent_thinking_response",
    SetAgentFeatureRequest(SetAgentFeatureRequestMessage) = "set_agent_feature_request"
        => SetAgentFeatureResponse(SetAgentFeatureResponseMessage) = "set_agent_feature_response",
    AgentConfigApplyRequest(AgentConfigApplyRequestMessage) = "agent.config.apply.request"
        => AgentConfigApplyResponse(AgentConfigApplyResponseMessage) = "agent.config.apply.response",
    AgentDetachRequest(AgentDetachRequestMessage) = "agent.detach.request"
        => AgentDetachResponse(AgentDetachResponseMessage) = "agent.detach.response",
    AgentRewindRequest(AgentRewindRequestMessage) = "agent.rewind.request"
        => AgentRewindResponse(AgentRewindResponseMessage) = "agent.rewind.response",
    DiffSubscribeRequest(DiffSubscribeRequest) = "diff.subscribe.request"
        => DiffSubscribeResponse(DiffSubscribeResponse) = "diff.subscribe.response",
    CheckoutStatusRequest(CheckoutStatusRequest) = "checkout_status_request"
        => CheckoutStatusResponse(CheckoutStatusResponse) = "checkout_status_response",
    CheckoutDiffGetRequest(CheckoutDiffGetRequest) = "checkout.diff.get.request"
        => CheckoutDiffGetResponse(CheckoutDiffGetResponse) = "checkout.diff.get.response",
    SubscribeCheckoutDiffRequest(SubscribeCheckoutDiffRequest) = "subscribe_checkout_diff_request"
        => SubscribeCheckoutDiffResponse(SubscribeCheckoutDiffResponse) = "subscribe_checkout_diff_response",
    CheckoutCommitRequest(CheckoutCommitRequest) = "checkout_commit_request"
        => CheckoutCommitResponse(CheckoutCommitResponse) = "checkout_commit_response",
    CheckoutMergeRequest(CheckoutMergeRequest) = "checkout_merge_request"
        => CheckoutMergeResponse(CheckoutMergeResponse) = "checkout_merge_response",
    CheckoutMergeFromBaseRequest(CheckoutMergeFromBaseRequest) = "checkout_merge_from_base_request"
        => CheckoutMergeFromBaseResponse(CheckoutMergeFromBaseResponse) = "checkout_merge_from_base_response",
    CheckoutPullRequest(CheckoutPullRequest) = "checkout_pull_request"
        => CheckoutPullResponse(CheckoutPullResponse) = "checkout_pull_response",
    CheckoutPushRequest(CheckoutPushRequest) = "checkout_push_request"
        => CheckoutPushResponse(CheckoutPushResponse) = "checkout_push_response",
    CheckoutRefreshRequest(CheckoutRefreshRequest) = "checkout.refresh.request"
        => CheckoutRefreshResponse(CheckoutRefreshResponse) = "checkout.refresh.response",
    CheckoutDiscardChangesRequest(CheckoutDiscardChangesRequest) = "checkout.discard_changes.request"
        => CheckoutDiscardChangesResponse(CheckoutDiscardChangesResponse) = "checkout.discard_changes.response",
    CheckoutPrCreateRequest(CheckoutPrCreateRequest) = "checkout_pr_create_request"
        => CheckoutPrCreateResponse(CheckoutPrCreateResponse) = "checkout_pr_create_response",
    CheckoutPrMergeRequest(CheckoutPrMergeRequest) = "checkout_pr_merge_request"
        => CheckoutPrMergeResponse(CheckoutPrMergeResponse) = "checkout_pr_merge_response",
    CheckoutForgeSetAutoMergeRequest(CheckoutForgeSetAutoMergeRequest) = "checkout.forge.set_auto_merge.request"
        => CheckoutForgeSetAutoMergeResponse(CheckoutForgeSetAutoMergeResponse) = "checkout.forge.set_auto_merge.response",
    CheckoutGithubSetAutoMergeRequest(CheckoutGithubSetAutoMergeRequest) = "checkout.github.set_auto_merge.request"
        => CheckoutGithubSetAutoMergeResponse(CheckoutGithubSetAutoMergeResponse) = "checkout.github.set_auto_merge.response",
    CheckoutCommitsListRequest(CheckoutCommitsListRequest) = "checkout.commits.list.request"
        => CheckoutCommitsListResponse(CheckoutCommitsListResponse) = "checkout.commits.list.response",
    CheckoutWorktreesListRequest(CheckoutWorktreesListRequest) = "checkout.worktrees.list.request"
        => CheckoutWorktreesListResponse(CheckoutWorktreesListResponse) = "checkout.worktrees.list.response",
    CheckoutCommitsFileDiffRequest(CheckoutCommitFileDiffRequest) = "checkout.commits.file_diff.request"
        => CheckoutCommitsFileDiffResponse(CheckoutCommitFileDiffResponse) = "checkout.commits.file_diff.response",
    CheckoutForgeGetCheckDetailsRequest(CheckoutForgeGetCheckDetailsRequest) = "checkout.forge.get_check_details.request"
        => CheckoutForgeGetCheckDetailsResponse(CheckoutForgeGetCheckDetailsResponse) = "checkout.forge.get_check_details.response",
    CheckoutGithubGetCheckDetailsRequest(CheckoutGithubGetCheckDetailsRequest) = "checkout.github.get_check_details.request"
        => CheckoutGithubGetCheckDetailsResponse(CheckoutGithubGetCheckDetailsResponse) = "checkout.github.get_check_details.response",
    CheckoutPrStatusRequest(CheckoutPrStatusRequest) = "checkout_pr_status_request"
        => CheckoutPrStatusResponse(CheckoutPrStatusResponse) = "checkout_pr_status_response",
    CheckoutSwitchBranchRequest(CheckoutSwitchBranchRequest) = "checkout_switch_branch_request"
        => CheckoutSwitchBranchResponse(CheckoutSwitchBranchResponse) = "checkout_switch_branch_response",
    CheckoutRenameBranchRequest(CheckoutRenameBranchRequest) = "checkout.rename_branch.request"
        => CheckoutRenameBranchResponse(CheckoutRenameBranchResponse) = "checkout.rename_branch.response",
    StashSaveRequest(StashSaveRequest) = "stash_save_request"
        => StashSaveResponse(StashSaveResponse) = "stash_save_response",
    StashPopRequest(StashPopRequest) = "stash_pop_request"
        => StashPopResponse(StashPopResponse) = "stash_pop_response",
    StashListRequest(StashListRequest) = "stash_list_request"
        => StashListResponse(StashListResponse) = "stash_list_response",
    ValidateBranchRequest(ValidateBranchRequest) = "validate_branch_request"
        => ValidateBranchResponse(ValidateBranchResponse) = "validate_branch_response",
    BranchSuggestionsRequest(BranchSuggestionsRequest) = "branch_suggestions_request"
        => BranchSuggestionsResponse(BranchSuggestionsResponse) = "branch_suggestions_response",
    ForgeSearchRequest(ForgeSearchRequest) = "forge.search.request"
        => ForgeSearchResponse(ForgeSearchResponse) = "forge.search.response" within 15,
    GithubSearchRequest(GitHubSearchRequest) = "github_search_request"
        => GithubSearchResponse(GitHubSearchResponse) = "github_search_response",
    DirectorySuggestionsRequest(DirectorySuggestionsRequest) = "directory_suggestions_request"
        => DirectorySuggestionsResponse(DirectorySuggestionsResponse) = "directory_suggestions_response",
    PaseoWorktreeListRequest(PaseoWorktreeListRequest) = "paseo_worktree_list_request"
        => PaseoWorktreeListResponse(PaseoWorktreeListResponse) = "paseo_worktree_list_response",
    PaseoWorktreeArchiveRequest(PaseoWorktreeArchiveRequest) = "paseo_worktree_archive_request"
        => PaseoWorktreeArchiveResponse(PaseoWorktreeArchiveResponse) = "paseo_worktree_archive_response" as_long_as it_takes,
    CreatePaseoWorktreeRequest(CreatePaseoWorktreeRequest) = "create_paseo_worktree_request"
        => CreatePaseoWorktreeResponse(CreatePaseoWorktreeResponse) = "create_paseo_worktree_response" as_long_as it_takes,
    WorkspaceSetupStatusRequest(WorkspaceSetupStatusRequest) = "workspace_setup_status_request"
        => WorkspaceSetupStatusResponse(WorkspaceSetupStatusResponseMessage) = "workspace_setup_status_response",
    WorkspaceSetupSubscribeRequest(WorkspaceSetupSubscribeRequest) = "workspace.setup.subscribe.request"
        => WorkspaceSetupSubscribeResponse(WorkspaceSetupSubscribeResponse) = "workspace.setup.subscribe.response",
    WorkspaceSetupRunRequest(WorkspaceSetupRunRequest) = "workspace.setup.run.request"
        => WorkspaceSetupRunResponse(WorkspaceSetupRunResponseMessage) = "workspace.setup.run.response",
    ListAvailableEditorsRequest(LegacyListAvailableEditorsRequest) = "list_available_editors_request"
        => ListAvailableEditorsResponse(LegacyListAvailableEditorsResponseMessage) = "list_available_editors_response",
    OpenInEditorRequest(LegacyOpenInEditorRequest) = "open_in_editor_request"
        => OpenInEditorResponse(LegacyOpenInEditorResponseMessage) = "open_in_editor_response",
    OpenProjectRequest(OpenProjectRequest) = "open_project_request"
        => OpenProjectResponse(OpenProjectResponseMessage) = "open_project_response" as_long_as it_takes,
    ProjectAddRequest(ProjectAddRequest) = "project.add.request"
        => ProjectAddResponse(ProjectAddResponse) = "project.add.response",
    ProjectCreateDirectoryRequest(ProjectCreateDirectoryRequest) = "project.create_directory.request"
        => ProjectCreateDirectoryResponse(ProjectCreateDirectoryResponse) = "project.create_directory.response",
    WorkspaceGithubSearchRepositoriesRequest(WorkspaceGithubSearchRepositoriesRequest) = "workspace.github.search_repositories.request"
        => WorkspaceGithubSearchRepositoriesResponse(WorkspaceGithubSearchRepositoriesResponse) = "workspace.github.search_repositories.response",
    ProjectGithubCloneRequest(ProjectGithubCloneRequest) = "project.github.clone.request"
        => ProjectGithubCloneResponse(ProjectGithubCloneResponse) = "project.github.clone.response" within 300,
    ArchiveWorkspaceRequest(ArchiveWorkspaceRequest) = "archive_workspace_request"
        => ArchiveWorkspaceResponse(ArchiveWorkspaceResponseMessage) = "archive_workspace_response" as_long_as it_takes,
    WorkspaceCreateRequest(WorkspaceCreateRequest) = "workspace.create.request"
        => WorkspaceCreateResponse(WorkspaceCreateResponse) = "workspace.create.response" as_long_as it_takes,
    AgentCreateRequest(AgentCreateRequest) = "agent.create.request"
        => AgentCreateResponse(AgentCreateResponse) = "agent.create.response" as_long_as it_takes,
    ImportAgentRequest(ImportAgentRequestMessage) = "import_agent_request"
        => Status(StatusMessage) = "status",
    // How agents were started before 0.8.
    CreateAgentRequest(CreateAgentRequestMessage) = "create_agent_request"
        => Status(StatusMessage) = "status" as_long_as it_takes,
    CreationSubscribeRequest(CreationSubscribeRequest) = "creation.subscribe.request"
        => CreationSubscribeResponse(CreationSubscribeResponse) = "creation.subscribe.response",
    WorkspaceClearAttentionRequest(WorkspaceClearAttentionRequest) = "workspace.clear_attention.request"
        => WorkspaceClearAttentionResponse(WorkspaceClearAttentionResponse) = "workspace.clear_attention.response",
    WorkspaceMarkUnreadRequest(WorkspaceMarkUnreadRequest) = "workspace.mark_unread.request"
        => WorkspaceMarkUnreadResponse(WorkspaceMarkUnreadResponse) = "workspace.mark_unread.response",
    FileExplorerRequest(FileExplorerRequest) = "file_explorer_request"
        => FileExplorerResponse(FileExplorerResponse) = "file_explorer_response",
    FsFileSubscribeRequest(FileSubscribeRequest) = "fs.file.subscribe.request"
        => FsFileSubscribeResponse(FileSubscribeResponse) = "fs.file.subscribe.response",
    FsFileUnsubscribeRequest(FileUnsubscribeRequest) = "fs.file.unsubscribe.request"
        => FsFileUnsubscribeResponse(FileUnsubscribeResponse) = "fs.file.unsubscribe.response",
    FsFileWriteRequest(FileWriteRequest) = "fs.file.write.request"
        => FsFileWriteResponse(FileWriteResponse) = "fs.file.write.response",
    FsEntryCreateRequest(FileEntryCreateRequest) = "fs.entry.create.request"
        => FsEntryCreateResponse(FileEntryCreateResponse) = "fs.entry.create.response",
    FsEntryRenameRequest(FileEntryRenameRequest) = "fs.entry.rename.request"
        => FsEntryRenameResponse(FileEntryRenameResponse) = "fs.entry.rename.response",
    FsEntryDuplicateRequest(FileEntryDuplicateRequest) = "fs.entry.duplicate.request"
        => FsEntryDuplicateResponse(FileEntryDuplicateResponse) = "fs.entry.duplicate.response",
    FsEntryDeleteRequest(FileEntryDeleteRequest) = "fs.entry.delete.request"
        => FsEntryDeleteResponse(FileEntryDeleteResponse) = "fs.entry.delete.response",
    ProjectIconRequest(ProjectIconRequest) = "project_icon_request"
        => ProjectIconResponse(ProjectIconResponse) = "project_icon_response",
    ProjectIconGetRequest(ProjectIconGetRequest) = "project.icon.get.request"
        => ProjectIconGetResponse(ProjectIconGetResponse) = "project.icon.get.response",
    FileDownloadTokenRequest(FileDownloadTokenRequest) = "file_download_token_request"
        => FileDownloadTokenResponse(FileDownloadTokenResponse) = "file_download_token_response",
    FileUploadRequest(FileUploadRequest) = "file.upload.request"
        => FileUploadResponse(FileUploadResponse) = "file.upload.response" as_long_as it_takes,
    Ping(PingMessage) = "ping"
        => Pong(PongMessage) = "pong",
    ListCommandsRequest(ListCommandsRequest) = "list_commands_request"
        => ListCommandsResponse(ListCommandsResponse) = "list_commands_response",
    PushUnregisterRequest(PushUnregisterRequest) = "push.unregister.request"
        => PushUnregisterResponse(PushUnregisterResponse) = "push.unregister.response" within 2,
    ListTerminalsRequest(ListTerminalsRequest) = "list_terminals_request"
        => ListTerminalsResponse(ListTerminalsResponse) = "list_terminals_response",
    SubscribeTerminalsRequest(SubscribeTerminalsRequest) = "subscribe_terminals_request"
        => TerminalsChanged(TerminalsChanged) = "terminals_changed",
    CreateTerminalRequest(CreateTerminalRequest) = "create_terminal_request"
        => CreateTerminalResponse(CreateTerminalResponse) = "create_terminal_response",
    TerminalRenameRequest(RenameTerminalRequest) = "terminal.rename.request"
        => TerminalRenameResponse(RenameTerminalResponse) = "terminal.rename.response",
    StartWorkspaceScriptRequest(StartWorkspaceScriptRequest) = "start_workspace_script_request"
        => StartWorkspaceScriptResponse(StartWorkspaceScriptResponseMessage) = "start_workspace_script_response",
    WorkspaceScriptListRequest(WorkspaceScriptListRequest) = "workspace.script.list.request"
        => WorkspaceScriptListResponse(WorkspaceScriptListResponseMessage) = "workspace.script.list.response",
    WorkspaceScriptStartRequest(WorkspaceScriptStartRequest) = "workspace.script.start.request"
        => WorkspaceScriptStartResponse(WorkspaceScriptStartResponseMessage) = "workspace.script.start.response",
    WorkspaceScriptStopRequest(WorkspaceScriptStopRequest) = "workspace.script.stop.request"
        => WorkspaceScriptStopResponse(WorkspaceScriptStopResponseMessage) = "workspace.script.stop.response",
    WorkspaceScriptTunnelOpenRequest(WorkspaceScriptTunnelOpenRequest) = "workspace.script.tunnel.open.request"
        => WorkspaceScriptTunnelOpenResponse(WorkspaceScriptTunnelOpenResponseMessage) = "workspace.script.tunnel.open.response" within 35,
    WorkspaceScriptTunnelCloseRequest(WorkspaceScriptTunnelCloseRequest) = "workspace.script.tunnel.close.request"
        => WorkspaceScriptTunnelCloseResponse(WorkspaceScriptTunnelCloseResponseMessage) = "workspace.script.tunnel.close.response",
    SubscribeTerminalRequest(SubscribeTerminalRequest) = "subscribe_terminal_request"
        => SubscribeTerminalResponse(SubscribeTerminalResponse) = "subscribe_terminal_response",
    KillTerminalRequest(KillTerminalRequest) = "kill_terminal_request"
        => KillTerminalResponse(KillTerminalResponse) = "kill_terminal_response",
    CaptureTerminalRequest(CaptureTerminalRequest) = "capture_terminal_request"
        => CaptureTerminalResponse(CaptureTerminalResponse) = "capture_terminal_response",
    ChatCreate(ChatCreateRequest) = "chat/create"
        => ChatCreateResponse(ChatCreateResponse) = "chat/create/response",
    ChatList(ChatListRequest) = "chat/list"
        => ChatListResponse(ChatListResponse) = "chat/list/response",
    ChatInspect(ChatInspectRequest) = "chat/inspect"
        => ChatInspectResponse(ChatInspectResponse) = "chat/inspect/response",
    ChatDelete(ChatDeleteRequest) = "chat/delete"
        => ChatDeleteResponse(ChatDeleteResponse) = "chat/delete/response",
    ChatPost(ChatPostRequest) = "chat/post"
        => ChatPostResponse(ChatPostResponse) = "chat/post/response",
    ChatRead(ChatReadRequest) = "chat/read"
        => ChatReadResponse(ChatReadResponse) = "chat/read/response",
    ChatWait(ChatWaitRequest) = "chat/wait"
        => ChatWaitResponse(ChatWaitResponse) = "chat/wait/response",
    ScheduleCreate(ScheduleCreateRequest) = "schedule/create"
        => ScheduleCreateResponse(ScheduleCreateResponse) = "schedule/create/response",
    ScheduleList(ScheduleListRequest) = "schedule/list"
        => ScheduleListResponse(ScheduleListResponse) = "schedule/list/response",
    SpeechLocalModelsListRequest(SpeechLocalModelsListRequest) = "speech.local_models.list.request"
        => SpeechLocalModelsListResponse(SpeechLocalModelsListResponse) = "speech.local_models.list.response",
    SpeechLocalModelsDownloadRequest(SpeechLocalModelsDownloadRequest) = "speech.local_models.download.request"
        => SpeechLocalModelsDownloadResponse(SpeechLocalModelsDownloadResponse) = "speech.local_models.download.response",
    SpeechLocalModelsDeleteRequest(SpeechLocalModelsDeleteRequest) = "speech.local_models.delete.request"
        => SpeechLocalModelsDeleteResponse(SpeechLocalModelsDeleteResponse) = "speech.local_models.delete.response",
    ScheduleInspect(ScheduleInspectRequest) = "schedule/inspect"
        => ScheduleInspectResponse(ScheduleInspectResponse) = "schedule/inspect/response",
    ScheduleLogs(ScheduleLogsRequest) = "schedule/logs"
        => ScheduleLogsResponse(ScheduleLogsResponse) = "schedule/logs/response",
    SchedulePause(SchedulePauseRequest) = "schedule/pause"
        => SchedulePauseResponse(SchedulePauseResponse) = "schedule/pause/response",
    ScheduleResume(ScheduleResumeRequest) = "schedule/resume"
        => ScheduleResumeResponse(ScheduleResumeResponse) = "schedule/resume/response",
    ScheduleDelete(ScheduleDeleteRequest) = "schedule/delete"
        => ScheduleDeleteResponse(ScheduleDeleteResponse) = "schedule/delete/response",
    ScheduleRunOnce(ScheduleRunOnceRequest) = "schedule/run-once"
        => ScheduleRunOnceResponse(ScheduleRunOnceResponse) = "schedule/run-once/response",
    ScheduleUpdate(ScheduleUpdateRequest) = "schedule/update"
        => ScheduleUpdateResponse(ScheduleUpdateResponse) = "schedule/update/response",
    LoopRun(LoopRunRequest) = "loop/run"
        => LoopRunResponse(LoopRunResponse) = "loop/run/response",
    LoopList(LoopListRequest) = "loop/list"
        => LoopListResponse(LoopListResponse) = "loop/list/response",
    LoopInspect(LoopInspectRequest) = "loop/inspect"
        => LoopInspectResponse(LoopInspectResponse) = "loop/inspect/response",
    LoopLogs(LoopLogsRequest) = "loop/logs"
        => LoopLogsResponse(LoopLogsResponse) = "loop/logs/response",
    LoopStop(LoopStopRequest) = "loop/stop"
        => LoopStopResponse(LoopStopResponse) = "loop/stop/response",
    PullRequestTimelineRequest(PullRequestTimelineRequest) = "pull_request_timeline_request"
        => PullRequestTimelineResponse(PullRequestTimelineResponse) = "pull_request_timeline_response",
}
