cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.4.4"
  sha256 arm:   "73c633c70c353f6a0d1493dafb990073d3061894f797a915a9cb35f5b7e65a23",
         intel: "be1ed6fec72fe1d09c100e05c526ca9ccea959dd6c57e6935abc6e230f762b7b"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
