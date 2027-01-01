output "eks_cluster_name" {
  description = "EKS cluster name for kubectl / Helm deployment."
  value       = module.eks.cluster_name
}

output "eks_cluster_endpoint" {
  description = "Kubernetes API endpoint."
  value       = module.eks.cluster_endpoint
}

output "postgres_endpoint" {
  description = "RDS PostgreSQL host:port."
  value       = aws_db_instance.postgres.endpoint
}

output "postgres_host" {
  description = "RDS PostgreSQL hostname for MLMS_TENANT_DATABASES__HOST."
  value       = aws_db_instance.postgres.address
}

output "s3_bucket_name" {
  description = "Primary encrypted S3 bucket created for Modern LMS."
  value       = aws_s3_bucket.storage.bucket
}
