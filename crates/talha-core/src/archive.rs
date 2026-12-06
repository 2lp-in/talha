use crate::domain::job::OutputFile;
use std::fs::File;
use std::path::Path;

/// Empacota múltiplos arquivos convertidos em um `.tar` não comprimido.
pub fn pack_outputs_as_tar(outputs: &[OutputFile], dest_tar: &Path) -> std::io::Result<()> {
    let tar_file = File::create(dest_tar)?;
    let mut builder = tar::Builder::new(tar_file);
    for out in outputs {
        let safe_name = Path::new(&out.file_name).file_name().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "nome inválido")
        })?;
        builder.append_path_with_name(&out.path, safe_name)?;
    }
    builder.finish()?;
    Ok(())
}
