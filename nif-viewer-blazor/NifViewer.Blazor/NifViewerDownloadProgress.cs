namespace NifViewer.Blazor;

/// <summary>Download progress of the viewer's wasm module.</summary>
/// <param name="BytesReceived">Bytes received so far, after decompression.</param>
/// <param name="TotalBytes">
/// Size of the module, or null while unknown: servers do not report it for
/// compressed downloads. Equals <paramref name="BytesReceived"/> once complete.
/// </param>
public sealed record NifViewerDownloadProgress(long BytesReceived, long? TotalBytes)
{
    /// <summary>True once everything is downloaded; the viewer then still has to start.</summary>
    public bool IsComplete => TotalBytes == BytesReceived;

    /// <summary>Progress from 0 to 1, or null while the total is unknown.</summary>
    public double? Fraction => TotalBytes > 0 ? Math.Min(1, (double)BytesReceived / TotalBytes.Value) : null;
}