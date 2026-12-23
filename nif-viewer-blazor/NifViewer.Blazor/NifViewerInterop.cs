using Microsoft.JSInterop;

namespace NifViewer.Blazor;

/// <summary>
/// JS interop wrapper around the wasm NIF viewer. Register with
/// <c>builder.Services.AddScoped&lt;NifViewerInterop&gt;()</c>.
/// </summary>
public sealed class NifViewerInterop(IJSRuntime jsRuntime) : IAsyncDisposable
{
    private const string ModulePath = "./_content/NifViewer.Blazor/nifviewer.interop.js";

    private IJSObjectReference? _module;

    private async ValueTask<IJSObjectReference> GetModuleAsync() =>
        _module ??= await jsRuntime.InvokeAsync<IJSObjectReference>("import", ModulePath);

    /// <summary>
    /// Downloads and initializes the wasm module. Idempotent. Other members do this
    /// on first use; call it earlier to download ahead of showing a viewer.
    /// </summary>
    public Task InitializeAsync() => InitializeAsync(null);

    /// <inheritdoc cref="InitializeAsync()"/>
    /// <param name="progress">Receives download progress, unless already downloaded.</param>
    public async Task InitializeAsync(IProgress<NifViewerDownloadProgress>? progress)
    {
        var module = await GetModuleAsync();
        using var progressRef = progress is null ? null : DotNetObjectReference.Create(new ProgressBridge(progress));
        await module.InvokeVoidAsync("init", progressRef);
    }

    /// <summary>
    /// Starts the renderer attached to the canvas with the given element id.
    /// Completes once the GPU device is ready; throws a
    /// <see cref="JSException"/> if initialisation fails (for example, no WebGPU adapter).
    /// </summary>
    public async Task AttachAsync(string canvasId)
    {
        await InitializeAsync();
        var module = await GetModuleAsync();
        await module.InvokeVoidAsync("attach", canvasId);
    }

    /// <summary>Returns the viewer lifecycle state and the latest load's progress.</summary>
    public async Task<NifViewerStatus> GetStatusAsync()
    {
        await InitializeAsync();
        var module = await GetModuleAsync();
        return await module.InvokeAsync<NifViewerStatus>("getStatus");
    }

    /// <summary>
    /// Loads a NIF model, resolving external dependencies (meshes, materials,
    /// textures) through <paramref name="resolver"/> if provided. Completes when
    /// the model has been converted and queued for upload; track upload and first
    /// frame with <see cref="GetStatusAsync"/> and <see cref="NifLoadResult.LoadTicket"/>.
    /// </summary>
    public async Task<NifLoadResult> LoadNifAsync(string name, byte[] nif, INifDependencyResolver? resolver = null)
    {
        var module = await GetModuleAsync();
        using var resolverRef = resolver is null ? null : DotNetObjectReference.Create(new ResolverBridge(resolver));
        var result = await module.InvokeAsync<LoadResultDto>("loadNif", name, nif, resolverRef);
        return new NifLoadResult(result.Missing ?? []) { LoadTicket = result.Ticket };
    }

    public async Task SetCameraSpeedAsync(float speed)
    {
        var module = await GetModuleAsync();
        await module.InvokeVoidAsync("setCameraSpeed", speed);
    }

    /// <summary>
    /// Shows or hides the control panel drawn on the canvas (hidden by default).
    /// </summary>
    public async Task SetControlsVisibleAsync(bool visible)
    {
        var module = await GetModuleAsync();
        await module.InvokeVoidAsync("setControlsVisible", visible);
    }

    /// <summary>Shows or hides a white light box around the model.</summary>
    public async Task SetLightboxAsync(bool shown)
    {
        var module = await GetModuleAsync();
        await module.InvokeVoidAsync("setLightbox", shown);
    }

    /// <summary>
    /// Parses the raw block structure of a NIF (header, block list, refs,
    /// string table) without rendering it. Returned as a
    /// <see cref="System.Text.Json.JsonElement"/> so the C# surface stays
    /// stable as the Rust side adds fields; pass it to
    /// <c>&lt;NifStructureView Structure="..." /&gt;</c>.
    /// </summary>
    public async Task<System.Text.Json.JsonElement> ParseNifStructureAsync(byte[] nif)
    {
        await InitializeAsync();
        var module = await GetModuleAsync();
        return await module.InvokeAsync<System.Text.Json.JsonElement>("parseNifStructure", nif);
    }

    public async Task SetLightAsync(NifLightSettings settings)
    {
        var module = await GetModuleAsync();
        await module.InvokeVoidAsync(
            "setLight",
            settings.R, settings.G, settings.B,
            settings.DirectionX, settings.DirectionY, settings.DirectionZ,
            settings.Intensity, settings.Ambient, settings.AutoOrbit);
    }

    public async ValueTask DisposeAsync()
    {
        if (_module is not null)
        {
            try
            {
                await _module.DisposeAsync();
            }
            catch (JSDisconnectedException)
            {
                // Circuit/page already gone; nothing to clean up.
            }
        }
    }

    private sealed record LoadResultDto(string[]? Missing, long Ticket);

    /// <summary>Exposes an <see cref="IProgress{T}"/> to JS.</summary>
    private sealed class ProgressBridge(IProgress<NifViewerDownloadProgress> progress)
    {
        [JSInvokable]
        public void Report(long received, long? total) => progress.Report(new(received, total));
    }

    /// <summary>Exposes an <see cref="INifDependencyResolver"/> to JS.</summary>
    private sealed class ResolverBridge(INifDependencyResolver resolver)
    {
        [JSInvokable]
        public Task<byte[]?> ResolveAsync(string path) => resolver.ResolveAsync(path);
    }
}
