use anyhow::Result;
use jiff::SignedDuration;
use rusty_discord_bot::datetime::days;
use rusty_discord_bot::{AppState, config::Config};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new("rusty_discord_bot=info,serenity=info,songbird=info")
        }))
        .init();

    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--noctis-recurring") {
        return rusty_discord_bot::scheduler::recurring::run_operator_command(&args[1..]).await;
    }

    let bot_only = args.first().is_some_and(|arg| arg == "--bot-only");
    let config = if bot_only {
        anyhow::ensure!(args.len() == 1, "usage: --bot-only");
        Config::from_env_for_bot()?
    } else {
        Config::from_env()?
    };
    let state = AppState::bootstrap(config).await?;

    let (shutdown_tx, _) = tokio::sync::broadcast::channel::<()>(1);
    let mut supervisor_shutdown_rx = shutdown_tx.subscribe();
    let web_shutdown_rx = (!bot_only).then(|| shutdown_tx.subscribe());
    let discord_shutdown_rx = shutdown_tx.subscribe();
    let janitor_shutdown_rx = shutdown_tx.subscribe();
    let economy_janitor_shutdown_rx = shutdown_tx.subscribe();
    let duty_shutdown_rx = shutdown_tx.subscribe();
    let help_forum_shutdown_rx = shutdown_tx.subscribe();
    let asset_analytics_shutdown_rx = shutdown_tx.subscribe();
    let companion_janitor_shutdown_rx = shutdown_tx.subscribe();
    let delete_janitor_shutdown_rx = shutdown_tx.subscribe();
    let ai_metering_janitor_shutdown_rx = shutdown_tx.subscribe();
    let integrations_janitor_shutdown_rx = shutdown_tx.subscribe();

    let shutdown_signal_tx = shutdown_tx.clone();
    let state_for_signal = state.clone();
    let signal = shutdown_signal()?;

    tokio::spawn(async move {
        signal.await;
        state_for_signal
            .is_shutting_down
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = shutdown_signal_tx.send(());
    });

    if bot_only {
        tracing::info!(
            lua_modules = state.scripts.manifests().await.len(),
            "bot-only mode loaded Lua modules"
        );
    }

    // The online Discord service supplies the live adapters to the one
    // supervisor. Offline execution retains the two database-only effects.
    let mut recurring_handle = (state.config.is_offline_mode()
        && state.config.discord_dev_guild_id.is_none())
    .then(|| {
        tokio::spawn(rusty_discord_bot::scheduler::recurring::run_worker(
            state.storage.clone(),
            shutdown_tx.subscribe(),
        ))
    });
    let mut web_handle = web_shutdown_rx.map(|rx| {
        tokio::spawn(rusty_discord_bot::web::serve_with_shutdown(
            state.clone(),
            rx,
        ))
    });
    let discord_handle = tokio::spawn(rusty_discord_bot::discord::run_with_shutdown(
        state.clone(),
        discord_shutdown_rx,
    ));
    let janitor_handle = tokio::spawn(rusty_discord_bot::storage::run_identity_history_janitor(
        state.storage.clone(),
        janitor_shutdown_rx,
        std::time::Duration::from_secs(3600),
    ));
    let economy_janitor_handle =
        tokio::spawn(rusty_discord_bot::storage::run_economy_idempotency_janitor(
            state.storage.clone(),
            Some(state.metrics.clone()),
            economy_janitor_shutdown_rx,
            std::time::Duration::from_secs(3600),
            SignedDuration::from_hours(24),
        ));
    let ai_metering_retention_days = std::env::var("AI_METERING_RETENTION_DAYS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(90);
    let ai_metering_janitor_handle = tokio::spawn(
        rusty_discord_bot::storage::run_ai_metering_idempotency_janitor(
            state.storage.clone(),
            Some(state.metrics.clone()),
            ai_metering_janitor_shutdown_rx,
            std::time::Duration::from_secs(3600),
            days(ai_metering_retention_days),
        ),
    );
    let integrations_janitor_handle = tokio::spawn(
        rusty_discord_bot::storage::run_integrations_retention_janitor(
            state.storage.clone(),
            integrations_janitor_shutdown_rx,
            std::time::Duration::from_secs(3600),
            days(30),
            days(90),
        ),
    );
    let duty_handle = tokio::spawn(rusty_discord_bot::duty::run_moderator_duty_reconciler_loop(
        state.clone(),
        duty_shutdown_rx,
        std::time::Duration::from_secs(60),
    ));
    let help_forum_handle = tokio::spawn(
        rusty_discord_bot::help_forum::run_help_forum_reconciler_loop(
            state.clone(),
            help_forum_shutdown_rx,
            std::time::Duration::from_secs(60),
        ),
    );
    let asset_analytics_handle = tokio::spawn(
        rusty_discord_bot::asset_analytics::run_asset_analytics_flush_loop(
            state.asset_analytics.clone(),
            asset_analytics_shutdown_rx,
            std::time::Duration::from_secs(30),
        ),
    );
    let companion_janitor_handle = tokio::spawn(
        rusty_discord_bot::discord::companion::run_companion_lock_janitor(
            companion_janitor_shutdown_rx,
            std::time::Duration::from_secs(300),
        ),
    );
    let delete_janitor_handle = tokio::spawn(rusty_discord_bot::discord::run_delete_queue_janitor(
        state.delete_coordinator.clone(),
        delete_janitor_shutdown_rx,
        std::time::Duration::from_secs(300),
    ));

    tokio::pin!(discord_handle);
    tokio::pin!(janitor_handle);
    tokio::pin!(economy_janitor_handle);
    tokio::pin!(ai_metering_janitor_handle);
    tokio::pin!(duty_handle);
    tokio::pin!(help_forum_handle);
    tokio::pin!(asset_analytics_handle);
    tokio::pin!(companion_janitor_handle);
    tokio::pin!(delete_janitor_handle);
    tokio::pin!(integrations_janitor_handle);

    let result = tokio::select! {
        // The dashboard normally lets the supervisor observe shutdown first.
        // Also bound the drain when the Discord client is still starting.
        _ = supervisor_shutdown_rx.recv(), if bot_only => Ok(()),
        res = async {
            match &mut web_handle {
                Some(handle) => handle.await,
                None => std::future::pending().await,
            }
        } => {
            match res {
                Ok(Ok(())) => {
                    tracing::info!("web service stopped cleanly");
                    Ok(())
                }
                Ok(Err(e)) => {
                    tracing::error!(?e, "web service failed with error");
                    Err(e)
                }
                Err(join_err) => {
                    tracing::error!(?join_err, "web task panicked");
                    Err(anyhow::anyhow!("web task panicked: {join_err}"))
                }
            }
        }
        res = &mut discord_handle => {
            match res {
                Ok(Ok(())) => {
                    tracing::info!("discord service stopped cleanly");
                    Ok(())
                }
                Ok(Err(e)) => {
                    tracing::error!(?e, "discord service failed with error");
                    Err(e)
                }
                Err(join_err) => {
                    tracing::error!(?join_err, "discord task panicked");
                    Err(anyhow::anyhow!("discord task panicked: {join_err}"))
                }
            }
        }
    };

    // If one service exited, initiate coordinated shutdown of the other
    state
        .is_shutting_down
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = shutdown_tx.send(());

    // Wait for the remaining service with bounded timeout
    let remaining_timeout = std::time::Duration::from_secs(10);
    let shutdown_drain = async {
        if let Some(handle) = &mut web_handle
            && !handle.is_finished()
        {
            let _ = handle.await;
        }
        if !discord_handle.is_finished() {
            let _ = (&mut discord_handle).await;
        }
        if !janitor_handle.is_finished() {
            let _ = (&mut janitor_handle).await;
        }
        if !economy_janitor_handle.is_finished() {
            let _ = (&mut economy_janitor_handle).await;
        }
        if !ai_metering_janitor_handle.is_finished() {
            let _ = (&mut ai_metering_janitor_handle).await;
        }
        if !duty_handle.is_finished() {
            let _ = (&mut duty_handle).await;
        }
        if !help_forum_handle.is_finished() {
            let _ = (&mut help_forum_handle).await;
        }
        if !asset_analytics_handle.is_finished() {
            let _ = (&mut asset_analytics_handle).await;
        }
        if !companion_janitor_handle.is_finished() {
            let _ = (&mut companion_janitor_handle).await;
        }
        if !delete_janitor_handle.is_finished() {
            let _ = (&mut delete_janitor_handle).await;
        }
        if let Some(handle) = &mut recurring_handle
            && !handle.is_finished()
        {
            let _ = handle.await;
        }
        if !integrations_janitor_handle.is_finished() {
            let _ = (&mut integrations_janitor_handle).await;
        }
    };

    if tokio::time::timeout(remaining_timeout, shutdown_drain)
        .await
        .is_err()
    {
        tracing::warn!("timed out waiting for background services to terminate during shutdown");
    }

    tracing::info!("rusty-discord-bot graceful shutdown complete");
    result
}

#[cfg(unix)]
fn shutdown_signal() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {
                tracing::info!("received SIGINT (Ctrl+C), initiating graceful shutdown");
            }
            _ = terminate.recv() => {
                tracing::info!("received SIGTERM, initiating graceful shutdown");
            }
        }
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl Future<Output = ()>> {
    Ok(async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
        tracing::info!("received SIGINT (Ctrl+C), initiating graceful shutdown");
    })
}
