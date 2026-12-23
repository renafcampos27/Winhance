namespace Winhance.Core.Features.Common.Interfaces;

/// <summary>Native power-value boundary. All reads/writes address an explicit scheme.</summary>
public interface IPowerValueOperations
{
    uint GetActiveScheme(out Guid scheme);
    uint Read(Guid scheme, Guid subgroup, Guid setting, bool ac, out uint value);
    uint Write(Guid scheme, Guid subgroup, Guid setting, bool ac, uint value);
    uint Activate(Guid scheme);
}
