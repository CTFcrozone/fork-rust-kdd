////////////////////////////////////
// kdd::docker - handle all docker actions
////

use std::path::PathBuf;

use super::{error::KddError, realm::Realm, Block, Kdd};
use crate::utils::exec_cmd_args;

impl Kdd {
	// e.g., docker build --rm -t localhost:5000/cstar-db:DROP-002-SNAPSHOT .
	pub fn d_build_block(&self, block: &Block, build_ctx: Option<&str>) -> Result<(), KddError> {
		let cwd = match build_ctx {
			Some(path) => PathBuf::from(path),
			None => self.dir.clone(),
		};

		let image_uri = &self.image_uri(block, None);
		let dockerfile = self.get_block_dir(block).join("Dockerfile");
		let dockerfile_relative = dockerfile
			.strip_prefix(&cwd)
			.map_err(|_| {
				KddError::FailDockerBuilder(format!(
					"Dockerfile {} is not inside build context {}",
					dockerfile.display(),
					cwd.display()
				))
			})?
			.to_str()
			.ok_or_else(|| KddError::FailDockerBuilder("Invalid Dockerfile path".into()))?;

		// exec command
		let args = &["build", "--rm", "-t", &image_uri, "-f", dockerfile_relative, "."];

		match exec_cmd_args(Some(&cwd), "docker", args) {
			Ok(_) => Ok(()),
			Err(ex) => Err(KddError::FailDockerBuilder(ex.to_string())),
		}
	}

	pub fn d_push(&self, realm: &Realm, names: Option<&[&str]>) -> Result<(), KddError> {
		let (blocks, _) = self.blocks_for_names(names, true)?;

		realm.provider().before_dpushes(&self.system, realm, &blocks)?;

		for block in blocks {
			self.d_push_block(realm, block)?;
		}

		Ok(())
	}

	pub fn d_push_block(&self, realm: &Realm, block: &Block) -> Result<(), KddError> {
		let cwd = &self.dir;

		let local_image_uri = &self.image_uri(block, None);
		let remote_image_uri = &self.image_uri(block, Some(realm));

		println!("======  Pushing image {} : {}", local_image_uri, remote_image_uri);
		// make sure the tags exist
		exec_cmd_args(Some(cwd), "docker", &["tag", local_image_uri, remote_image_uri])?;

		match (realm.is_local_registry(), exec_cmd_args(Some(cwd), "docker", &["push", remote_image_uri])) {
			// push successful, just forward Ok(())
			(_, Ok(_)) => {
				println!("====== /Pushing image {} : {} - DONE\n", local_image_uri, remote_image_uri);
				Ok(())
			}
			// if local registry realm and error, canot be recovered, forward error
			(true, Err(ex)) => {
				println!("Failed to do a docker push (cause: {})", ex);
				Err(KddError::DpushFailed(ex.to_string()))
			}
			// if remote realm, then, try to recover one time
			(false, Err(ex)) => {
				println!("Failed to do a docker push (cause: {})", ex);
				println!("Trying to recover...");
				// authenticate, and ignore error for now (will fail later)
				let _ = realm.provider().docker_auth(realm);
				// try again
				match exec_cmd_args(Some(cwd), "docker", &["push", remote_image_uri]) {
					Ok(_) => {
						println!("Recovered OK!");
						println!("====== /Pushing image {} : {} - DONE\n", local_image_uri, remote_image_uri);
						Ok(())
					}
					Err(ex) => {
						println!("Failed recover (cause: {})", ex);
						println!("====== /Pushing image {} : {} - FAILED\n", local_image_uri, remote_image_uri);
						Err(KddError::DpushFailed(ex.to_string()))
					}
				}
			}
		}
	}

	fn image_uri(&self, block: &Block, realm: Option<&Realm>) -> String {
		let registry = realm.map(|r| r.registry.as_deref()).flatten().unwrap_or("localhost:5000");
		let registry = registry.trim_end_matches('/');
		let image_name = self.image_name(block);

		format!("{}/{}:{}", registry, &image_name, self.image_tag())
	}
}
